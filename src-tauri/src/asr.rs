use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::{SinkExt, StreamExt};
use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::Sha256;
use std::time::Duration;
use tokio_tungstenite::{connect_async, tungstenite::Message};
use url::Url;

#[derive(Clone)]
pub struct XfyunCredentials {
    pub app_id: String,
    pub api_key: String,
    pub api_secret: String,
}

impl XfyunCredentials {
    pub fn is_complete(&self) -> bool {
        !self.app_id.trim().is_empty()
            && !self.api_key.trim().is_empty()
            && !self.api_secret.trim().is_empty()
    }
}

fn auth_url(credentials: &XfyunCredentials) -> Result<Url, String> {
    let host = "iat-api.xfyun.cn";
    let path = "/v2/iat";
    let date = chrono::Utc::now()
        .format("%a, %d %b %Y %H:%M:%S GMT")
        .to_string();
    let origin = format!("host: {host}\ndate: {date}\nGET {path} HTTP/1.1");
    let mut mac = Hmac::<Sha256>::new_from_slice(credentials.api_secret.as_bytes())
        .map_err(|_| "讯飞 APISecret 无效".to_string())?;
    mac.update(origin.as_bytes());
    let signature = STANDARD.encode(mac.finalize().into_bytes());
    let authorization = STANDARD.encode(format!(
        "api_key=\"{}\", algorithm=\"hmac-sha256\", headers=\"host date request-line\", signature=\"{}\"",
        credentials.api_key, signature
    ));
    let mut url =
        Url::parse("wss://iat-api.xfyun.cn/v2/iat").map_err(|e| format!("讯飞地址无效：{e}"))?;
    url.query_pairs_mut()
        .append_pair("authorization", &authorization)
        .append_pair("date", &date)
        .append_pair("host", host);
    Ok(url)
}

pub async fn transcribe(
    samples: Vec<i16>,
    credentials: XfyunCredentials,
) -> Result<String, String> {
    if !credentials.is_complete() {
        return Err("尚未配置完整的讯飞 ASR 凭据".into());
    }
    if samples.is_empty() || samples.len() > 60 * 16_000 {
        return Err("语音片段为空或超过 60 秒".into());
    }
    let url = auth_url(&credentials)?;
    let (socket, _) = tokio::time::timeout(Duration::from_secs(8), connect_async(url.as_str()))
        .await
        .map_err(|_| "连接讯飞 ASR 超时")?
        .map_err(|_| "连接讯飞 ASR 失败，请检查网络和凭据")?;
    crate::usage::record(crate::usage::CAT_ASR, 0, 0).await;
    let (mut write, mut read) = socket.split();
    let duration = Duration::from_millis(samples.len() as u64 / 16);
    let upload = async {
        let mut clock = tokio::time::interval(Duration::from_millis(40));
        clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut pcm = Vec::with_capacity(1280);
        for (index, chunk) in samples.chunks(640).enumerate() {
            clock.tick().await;
            pcm.clear();
            pcm.extend(chunk.iter().flat_map(|sample| sample.to_le_bytes()));
            let mut payload = serde_json::json!({
                "data":{"status":u8::from(index!=0),"format":"audio/L16;rate=16000","encoding":"raw","audio":STANDARD.encode(&pcm)}
            });
            if index == 0 {
                payload["common"] = serde_json::json!({"app_id":credentials.app_id});
                payload["business"] = serde_json::json!({
                    "language":"zh_cn","domain":"iat","accent":"mandarin","ptt":1,"rlang":"zh-cn"
                });
            }
            write
                .send(Message::Text(payload.to_string().into()))
                .await
                .map_err(|_| "上传语音失败")?;
        }
        let finish = serde_json::json!({"data":{"status":2,"format":"audio/L16;rate=16000","encoding":"raw","audio":""}});
        write
            .send(Message::Text(finish.to_string().into()))
            .await
            .map_err(|_| "结束语音上传失败".to_string())
    };
    let receive = async {
        let mut text = String::new();
        while let Some(message) = read.next().await {
            let Message::Text(raw) = message.map_err(|_| "接收讯飞结果失败")? else {
                continue;
            };
            if append_result(&mut text, &raw)? {
                let text = text.trim();
                if text.is_empty() {
                    return Err("讯飞没有识别出文字".into());
                }
                return Ok(text.to_string());
            }
        }
        Err("听写中断，未收到完整结果".into())
    };
    // 边上传边读，服务端提前报错时立刻停止发送。超时后释放录音处理状态。
    tokio::time::timeout(duration + Duration::from_secs(15), async {
        tokio::pin!(receive);
        tokio::select! {
            result=&mut receive=>result,
            sent=upload=>{sent?;receive.await}
        }
    })
    .await
    .map_err(|_| "讯飞听写超时，请重试".to_string())?
}

fn append_result(text: &mut String, raw: &str) -> Result<bool, String> {
    let value: Value = serde_json::from_str(raw).map_err(|_| "讯飞结果格式错误")?;
    let code = value
        .get("code")
        .and_then(Value::as_i64)
        .ok_or("讯飞结果缺少状态码")?;
    if code != 0 {
        return Err(format!("讯飞 ASR 错误，状态码 {code}"));
    }
    if let Some(words) = value.pointer("/data/result/ws").and_then(Value::as_array) {
        for word in words {
            if let Some(value) = word.pointer("/cw/0/w").and_then(Value::as_str) {
                text.push_str(value);
            }
        }
    }
    Ok(value.pointer("/data/status").and_then(Value::as_i64) == Some(2))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auth_url_contains_required_fields_without_exposing_secret() {
        let credentials = XfyunCredentials {
            app_id: "app".into(),
            api_key: "key".into(),
            api_secret: "secret".into(),
        };
        let url = auth_url(&credentials).unwrap().to_string();
        assert!(url.contains("authorization="));
        assert!(url.contains("date="));
        assert!(!url.contains("secret"));
    }

    #[test]
    fn commits_only_the_final_transcript_and_does_not_echo_provider_errors() {
        let mut text = String::new();
        assert!(!append_result(
            &mut text,
            r#"{"code":0,"data":{"status":1,"result":{"ws":[{"cw":[{"w":"你"},{"w":"里"}]}]}}}"#
        )
        .unwrap());
        assert!(append_result(
            &mut text,
            r#"{"code":0,"data":{"status":2,"result":{"ws":[{"cw":[{"w":"好"}]}]}}}"#
        )
        .unwrap());
        assert_eq!(text, "你好");
        let error = append_result(&mut text, r#"{"code":42,"message":"private"}"#).unwrap_err();
        assert!(error.contains("42") && !error.contains("private"));
    }

    #[tokio::test]
    #[ignore = "需要实际的讯飞凭据和网络连接"]
    async fn live_credentials_can_reach_xfyun() {
        let credentials = XfyunCredentials {
            app_id: std::env::var("XFYUN_ASR_APP_ID").unwrap(),
            api_key: std::env::var("XFYUN_ASR_API_KEY").unwrap(),
            api_secret: std::env::var("XFYUN_ASR_API_SECRET").unwrap(),
        };
        let result = transcribe(vec![0; 16_000], credentials).await;
        assert!(result.is_ok() || result.unwrap_err().contains("没有识别出文字"));
    }
}
