//! 心情是短期、随时间衰减的角色状态。单条回复的表情可以更鲜明，空闲时才回到当前心情。
//! 不把用户沉默当作负面反馈，也不把角色心情当成对用户的心理判断。
use crate::db::{DbState, Message};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use tauri::State;

const HOUR: i64 = 3_600_000;

#[derive(Debug, Clone, Copy, Default)]
pub struct Mood {
    valence: f64,
    energy: f64,
    warmth: f64,
    updated_at: i64,
    quiet_until: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MoodView {
    pub label: &'static str,
    pub emotion: &'static str,
    pub description: &'static str,
    pub quiet_until: i64,
    pub updated_at: i64,
}

impl Mood {
    pub fn load(conn: &Connection, session: &str, now: i64) -> rusqlite::Result<Self> {
        let state = conn.query_row(
            "SELECT valence,energy,warmth,updated_at,quiet_until FROM companion_mood WHERE session=?",
            [session], |r| Ok(Self {
                valence: r.get(0)?, energy: r.get(1)?, warmth: r.get(2)?,
                updated_at: r.get(3)?, quiet_until: r.get(4)?,
            })
        ).optional()?.unwrap_or_default();
        Ok(state.decayed(now))
    }

    fn decayed(mut self, now: i64) -> Self {
        let elapsed = now.saturating_sub(self.updated_at).max(0) as f64 / HOUR as f64;
        self.valence *= 0.5_f64.powf(elapsed / 2.0);
        self.energy *= 0.5_f64.powf(elapsed);
        self.warmth *= 0.5_f64.powf(elapsed / 6.0);
        if self.quiet_until <= now {
            self.quiet_until = 0;
        }
        self
    }

    /// 只由真实互动推动，避免主动消息反过来强化自身语气。
    fn after_turn(mut self, user: &str, emotion: &str, now: i64) -> Self {
        let contains = |keys: &[&str]| keys.iter().any(|key| user.contains(key));
        let (valence, energy, warmth) = if contains(&[
            "难过",
            "伤心",
            "不开心",
            "很累",
            "好累",
            "心烦",
            "撑不住",
            "焦虑",
            "失眠",
        ]) {
            (-0.48, -0.45, 0.15)
        } else if quiet_hours(user) > 0 {
            (-0.05, -0.65, 0.05)
        } else if contains(&[
            "太好了",
            "很开心",
            "好开心",
            "成功了",
            "好高兴",
            "太棒了",
            "好消息",
        ]) {
            (0.51, 0.20, 0.08)
        } else if contains(&["谢谢你", "多亏你", "喜欢你", "有你真好", "谢谢洛琪希"])
        {
            (0.28, 0.08, 0.46)
        } else {
            match emotion {
                "happy" => (0.55, 0.2, 0.12),
                "affectionate" => (0.28, 0.04, 0.62),
                "shy" => (0.15, -0.08, 0.45),
                "sad" => (-0.42, -0.3, 0.08),
                "battle" => (0.2, 0.7, 0.02),
                "angry" => (-0.24, 0.35, 0.0),
                "self_deprecating" => (-0.1, -0.15, 0.1),
                _ => (0.02, 0.0, 0.02),
            }
        };
        self.valence = (self.valence * 0.58 + valence).clamp(-1.0, 1.0);
        self.energy = (self.energy * 0.55 + energy).clamp(-1.0, 1.0);
        self.warmth = (self.warmth * 0.7 + warmth).clamp(0.0, 1.0);
        self.updated_at = now;
        self
    }

    pub fn view(self) -> MoodView {
        let (label, emotion, description) = if self.valence < -0.22 {
            ("挂念", "sad", "放慢语气，先听对方说，少问问题。")
        } else if self.energy < -0.32 {
            ("安静", "calm", "适合安静陪伴，给对方留些空间。")
        } else if self.energy > 0.55 {
            ("振奋", "battle", "有精神，愿意一起迎接挑战。")
        } else if self.warmth > 0.54 {
            ("亲近", "affectionate", "说话更柔和，可以自然地表达关心。")
        } else if self.valence > 0.29 {
            ("愉快", "happy", "心情轻快，偶尔开个小玩笑。")
        } else if self.warmth > 0.36 {
            ("腼腆", "shy", "略微害羞，表达克制而真诚。")
        } else {
            ("平静", "calm", "自在地陪伴，顺着对方的话题聊。")
        };
        MoodView {
            label,
            emotion,
            description,
            quiet_until: self.quiet_until,
            updated_at: self.updated_at,
        }
    }

    pub fn prompt(self) -> String {
        let view = self.view();
        format!("你此刻有些{}。{}这只是语气底色，不必说明自己的状态，不要索求关注或让用户负责你的情绪。先回应对方此刻的需要。",view.label,view.description)
    }

    pub fn quiet(self, now: i64) -> bool {
        self.quiet_until > now
    }

    pub fn pause_ms(self) -> i64 {
        if self.energy < -0.25 || self.valence < -0.2 {
            30 * 60_000
        } else {
            5 * 60_000
        }
    }

    fn store(self, conn: &Connection, session: &str) -> rusqlite::Result<()> {
        conn.execute(
            "INSERT INTO companion_mood(session,valence,energy,warmth,updated_at,quiet_until)
             VALUES(?,?,?,?,?,?) ON CONFLICT(session) DO UPDATE SET
             valence=excluded.valence, energy=excluded.energy, warmth=excluded.warmth,
             updated_at=excluded.updated_at, quiet_until=excluded.quiet_until",
            params![
                session,
                self.valence,
                self.energy,
                self.warmth,
                self.updated_at,
                self.quiet_until
            ],
        )?;
        Ok(())
    }
}

fn quiet_hours(user: &str) -> i64 {
    let text = user.trim().trim_end_matches([
        '。', '！', '~', '～', '!', '呀', '啦', '哦', '吧', '…', '，', '哈',
    ]);
    if [
        "怎么说",
        "翻译",
        "教我",
        "和我说",
        "跟我说",
        "给我说",
        "对我说",
        "提醒我",
        "别说",
        "不要说",
    ]
    .iter()
    .any(|v| text.contains(v))
    {
        return 0;
    }
    if ["晚安", "我去睡了", "我先睡了", "我睡了", "我要睡觉了"]
        .iter()
        .any(|s| text.ends_with(s))
    {
        8
    } else if [
        "别打扰",
        "别打扰我",
        "不要打扰我",
        "让我静静",
        "我想静静",
        "先不聊了",
        "我先忙了",
        "先别说话",
        "先安静一会",
    ]
    .iter()
    .any(|s| text.ends_with(s))
    {
        2
    } else {
        0
    }
}

/// 先处理明确的安静请求，即使网络不通也要生效。用户下一次主动开口后自动恢复。
pub fn on_input(conn: &Connection, input: &Message) -> rusqlite::Result<Mood> {
    let now = input.created_at;
    let mut state = Mood::load(conn, &input.session, now)?;
    let hours = quiet_hours(&input.content);
    if hours > 0 || state.quiet_until > 0 {
        state.quiet_until = if hours == 0 {
            0
        } else {
            now.saturating_add(hours * HOUR)
        };
        if hours > 0 {
            state.energy = state.energy.min(-0.42);
        }
        state.updated_at = now;
        state.store(conn, &input.session)?;
    }
    Ok(state)
}

pub fn on_reply(conn: &Connection, input: &Message, reply: &Message) -> rusqlite::Result<MoodView> {
    let state = Mood::load(conn, &input.session, reply.created_at)?.after_turn(
        &input.content,
        reply.emotion.as_deref().unwrap_or("calm"),
        reply.created_at,
    );
    state.store(conn, &input.session)?;
    Ok(state.view())
}

#[tauri::command]
pub async fn get_mood(db_state: State<'_, DbState>) -> Result<MoodView, String> {
    let conn = db_state.0.lock().await;
    let settings = crate::db::get_settings(&conn).map_err(|e| e.to_string())?;
    let session = crate::reply::study_session(&settings);
    Mood::load(&conn, session, chrono::Utc::now().timestamp_millis())
        .map(Mood::view)
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mood_does_not_stick_or_accumulate_without_bounds() {
        let mut mood = Mood::default();
        for _ in 0..100 {
            mood = mood.after_turn("好呀", "happy", HOUR);
        }
        assert_eq!(mood.view().label, "愉快");
        assert!(mood.valence <= 1.0 && mood.energy <= 1.0);
        assert_eq!(mood.decayed(25 * HOUR).view().label, "平静");
        let low = Mood::default().after_turn("今天不开心", "happy", HOUR);
        assert_eq!(low.view().label, "挂念");
        assert!(low.pause_ms() > mood.pause_ms());
    }

    #[test]
    fn mood_and_quiet_period_survive_restart_and_stay_in_their_session() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let conn = crate::db::open(&path).unwrap();
        let mut input = Message {
            id: "u".into(),
            role: "user".into(),
            content: "晚安！".into(),
            japanese_text: None,
            trigger_type: "user_text".into(),
            session: "main".into(),
            created_at: HOUR,
            quiz: None,
            emotion: None,
        };
        on_input(&conn, &input).unwrap();
        on_reply(&conn, &input, &input).unwrap();
        drop(conn);
        let conn = crate::db::open(&path).unwrap();
        let mood = Mood::load(&conn, "main", HOUR + 1).unwrap();
        assert!(mood.quiet(2 * HOUR));
        assert_eq!(mood.view().label, "安静");
        assert!(!Mood::load(&conn, "study", HOUR + 1)
            .unwrap()
            .quiet(2 * HOUR));
        assert!(!Mood::load(&conn, "main", 10 * HOUR)
            .unwrap()
            .quiet(10 * HOUR));
        input.content = "我又回来了".into();
        input.created_at = 2 * HOUR;
        on_input(&conn, &input).unwrap();
        assert!(!Mood::load(&conn, "main", 2 * HOUR).unwrap().quiet(2 * HOUR));
    }

    #[test]
    fn quiet_request_is_distinct_from_talking_about_goodnight() {
        assert_eq!(quiet_hours("今天就先这样，晚安啦！"), 8);
        assert_eq!(quiet_hours("教我用日语说晚安"), 0);
        assert_eq!(quiet_hours("和我说晚安"), 0);
        assert_eq!(quiet_hours("先别打扰我吧"), 2);
        assert_eq!(
            Mood::default()
                .after_turn("今天太开心了，好消息", "calm", 1)
                .view()
                .label,
            "愉快"
        );
    }
}
