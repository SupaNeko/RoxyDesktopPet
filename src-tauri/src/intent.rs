//! 只在本轮有相应需求时提供工具。规则只决定可见范围，是否调用由同一次对话请求决定。
use crate::db::{AppSettings, Message};

/// 词表用空格或换行分隔，仅匹配字面短语。这里不分词，也不发起意图分类请求。
fn has(text: &str, phrases: &str) -> bool {
    phrases
        .split_ascii_whitespace()
        .any(|phrase| text.contains(phrase))
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum External {
    #[default]
    None,
    Web,
    Mcp,
    Lookup,
}

impl External {
    pub fn web(self) -> bool {
        matches!(self, Self::Web | Self::Lookup)
    }
    pub fn mcp(self) -> bool {
        matches!(self, Self::Mcp | Self::Lookup)
    }
}

#[derive(Default, Clone, Copy)]
pub struct Intent {
    pub recall: bool,
    pub create: bool,
    pub repeat: bool,
    pub list: bool,
    pub cancel: bool,
    pub external: External,
    pub task_status: bool,
}

fn time_hint(text: &str) -> bool {
    has(
        text,
        "分钟 小时 半小时 秒后 明天 明早 明晚 后天 早上 早晨 中午 下午
             晚上 半夜 今晚 每天 每周 每隔 到时 到点",
    ) || text
        .chars()
        .zip(text.chars().skip(1))
        .any(|(a, b)| "0123456789一二三四五六七八九十两".contains(a) && "点时:：".contains(b))
}

/// 只有紧邻上轮明确要求设置提醒并且助手在询问时间，补充时间才有创建权限。
fn time_question_source<'a>(user: &Message, history: &'a [Message]) -> Option<&'a str> {
    if !time_hint(&user.content) {
        return None;
    }
    let mut preceding = history.iter().rev().filter(|m| m.id != user.id);
    let question = preceding.next()?;
    let request = preceding.next()?;
    (question.role == "assistant"
        && request.role == "user"
        && question.session == user.session
        && request.session == user.session
        && (0..10 * 60_000).contains(&user.created_at.saturating_sub(question.created_at))
        && reminder_request(&request.content)
        && !reminder_negative(&request.content)
        && !has(&request.content, "怎么 如何 取消 删除 查询 哪些")
        && has(
            &question.content,
            "几点 什么时候 多长时间 多久 什么时间 具体时间",
        ))
    .then_some(request.content.as_str())
}

fn reminder_request(text: &str) -> bool {
    let target = has(text, "提醒 闹钟 闹铃 定时 待办 备忘 日程 倒计时 计时器");
    has(
        text,
        "提醒我 记得提醒 给我提醒 提醒一下 通知我 记得叫 记得喊 别忘了叫 到点喊 定时叫",
    ) || (target
        && has(
            text,
            "添加 新建 创建 设置 安排 帮我定 帮我设 帮我记 加个 记下 加一
              定一个 设一个 设个 定个 记个 设为 加到",
        ))
        || (time_hint(text) && has(text, "叫我 喊我 提醒 倒计时 闹钟 闹铃"))
}

fn one_time_only(text: &str) -> bool {
    has(text, "不重复 不循环 别重复 不要重复 不要循环 只提醒一次 只提醒这次 只要一次 仅一次 仅这次 只要这一次 就一次")
}

fn wants_repeat(text: &str) -> bool {
    if one_time_only(text) {
        return false;
    }
    if has(
        text,
        "每天 每日 每早 每晚 每周 每星期 每个星期 每个礼拜 每个周 每个工作日 每个早上 每个晚上 每隔 每小时 每分钟 每工作日 重复提醒 循环提醒 定期提醒",
    ) {
        return true;
    }
    // “每 30 分钟”“每两个小时”是周期，“检查每个文件”“复习每个单词”不是。
    text.match_indices('每').any(|(i, _)| {
        let rest = text[i + '每'.len_utf8()..].trim_start();
        let unit = rest.trim_start_matches(|c: char| {
            c.is_ascii_digit() || "一二三四五六七八九十百千两半零".contains(c)
        });
        if unit.len() == rest.len() {
            return false;
        }
        let unit = unit.trim_start().trim_start_matches('个').trim_start();
        ["分钟", "小时", "刻钟", "天", "日", "周", "星期"]
            .iter()
            .any(|word| unit.starts_with(word))
    })
}

fn reminder_negative(text: &str) -> bool {
    has(
        text,
        "别提醒 不用提醒 不要提醒 不需要提醒 不用再 不要再 不必 别设置
             不要设置 别创建 不要创建 别再 算了 不用了 不设 不要叫 别叫 别喊
             不想被 无需提醒 不需要你提醒 不要你提醒 别老提醒 别总提醒 不用你提醒 不必再提醒",
    )
}

pub fn task_status(text: &str) -> bool {
    has(text,"刚才的任务 查到没 查好了吗 查得怎样 查得怎么样 任务进度 任务状态 结果呢 有结果了吗 查完了吗 后台在做什么 整理好了吗 整理完了吗")
        || (text.contains("后台任务") && has(text,"什么 哪些 怎样 怎么样 进展 完成了吗 进度"))
}

impl Intent {
    pub fn for_turn(user: &Message, history: &[Message]) -> Self {
        if user.session != "main" {
            return Self {
                task_status: task_status(&user.content),
                ..Default::default()
            };
        }
        let lower = user.content.to_lowercase();
        let text = lower.as_str();
        let target = has(text, "提醒 闹钟 闹铃 定时 待办 备忘 日程 倒计时 计时器");
        // “别再提醒我喝水”可能只是在表达交流偏好。只有明确的取消动作才能开放删除。
        let stop = has(text, "取消 删除 移除 撤销 删掉 删了 去掉 停掉 关掉 清空");
        let discuss = has(
            text,
            "怎么设置 如何设置 如何删除 怎么取消 怎么删除 如何取消 提醒功能
             举个例子 翻译 的意思 代码里 怎么实现 怎么写",
        );
        let cancel = target
            && stop
            && !discuss
            && !has(
                text,
                "不要删 别删 不取消 别取消 不要取消 别移除 不用取消 不要清空
             别清空 别撤销 不要移除",
            );
        let clarification = time_question_source(user, history);
        let query = target
            && has(
                text,
                "哪些 有什么 还有什么 还有几个 还有多少 多少个 几点响 设了什么
             列出 查询 查下 查看 清单 列表 设过的 提醒我什么 提醒我的是 提醒我的事 有提醒吗",
            );
        let create = !query
            && !discuss
            && !stop
            && !reminder_negative(text)
            && !has(
                text,
                "谢谢你的提醒 提醒过 提醒了我 刚才提醒 提醒我什么 提醒我的是
             提醒我的事 已经提醒",
            )
            && (reminder_request(text) || clarification.is_some());
        let repeat = create
            && (wants_repeat(text)
                || (clarification.is_some_and(wants_repeat) && !one_time_only(text)));
        let list = query
            || cancel
            || ((target || has(text, "安排 要做的事 要做什么 我的计划"))
                && has(
                    text,
                    "哪些 有什么 列出 还有 多少 几点 看看 查看 查下 查询 什么 清单
             列表 所有 待办呢 告诉我 没做 是哪",
                ));
        let recall = has(
            text,
            "记忆 上次 之前 说过 还记 记不记得 我的爱好 我的目标 认识我
             我的计划 我叫什么 我的习惯 我们一起 以前 我的偏好 记得我
             我喜欢什么 我最喜欢",
        );
        let task_status = task_status(text);
        let external = if create || cancel || list || task_status {
            External::None
        } else {
            external_request(text)
        };
        Self {
            create,
            repeat,
            list,
            cancel,
            recall,
            task_status,
            external,
        }
    }
}

/// 短指令直接出本地题，不需要模型重读词表。有题型、范围等附加要求时仍交给会话判断。
pub fn quick_quiz(text: &str) -> bool {
    matches!(
        text.trim()
            .trim_end_matches(['。', '！', '!', '吧', '呀', '啦', '~', '～']),
        "考我"
            | "考考我"
            | "考我一下"
            | "出题"
            | "出一道题"
            | "给我出道题"
            | "来一题"
            | "来一道"
            | "来道题"
            | "给我一题"
            | "再来一道"
            | "再来一题"
            | "下一题"
            | "练一题"
            | "开始复习"
    )
}

/// 普通消息即使开启了学习模式，也不必带上整份候选词表。
pub fn study_request(text: &str) -> bool {
    if crate::learning_intent::another_subject(text) {
        return false;
    }
    if quick_quiz(text) || has(text,
        "别出题 不要出题 不要考 别考 不用出题 不出题 不要再考 暂停出题 停止出题 停止复习 暂停复习 不是要出题 为什么出题 如何出题 怎么出题 不想复习") {
        return false;
    }
    has(text,"考考我 考我 你来考 出题 出个题 出道题 出一题 出一道 一道题 再来一道 测验我 测试我 小测 刷题 三选一 读音题 释义题 拼写题 来个题 来道题 下一道")
        || (has(text,"复习 练习 背词 背单词") && has(text,"带我 开始 我想 请你 给我 帮我 来点 来一组 来个"))
}

fn external_request(text: &str) -> External {
    if has(
        text,
        "不用查 别查 不要查 不用搜 不要搜 别搜 别联网 不要联网 不用联网
             别调用 不要调用 不要播放 别播放 别再 不要再 不用工具 不要用工具
             别用工具",
    ) {
        return External::None;
    }
    let integration = has(
        text,
        "调用工具 使用工具 用工具 放首 放一首 切歌 下一首 上一首 暂停音乐
             暂停播放 继续播放 播放一下 帮我播放 帮我打开 帮我关闭 请播放",
    ) || text.starts_with("播放") && !has(text, "播放的 播放中 播放器 播放什么")
        || text.contains("mcp") && has(text, "用 调用 通过 执行 帮我 查询 查一下");
    if integration {
        return External::Mcp;
    }
    if has(
        text,
        "联网查 联网搜 上网查 上网搜 网上查 网上搜 网页搜索 搜索引擎查",
    ) {
        return External::Web;
    }
    // 查询本机信息和旧记忆不应悄悄转成云端搜索，关闭授权时亦然。
    if requested_system(text).any()
        || has(
            text,
            "我的记忆 我的文档 我的偏好 我们的对话 以前聊 我说过 聊天记录",
        )
    {
        return External::None;
    }
    let explicit = has(
        text,
        "搜一下 搜一搜 查一下 搜搜 帮我搜 查查 帮我查 查一查 查资料
             帮我找 查找资料 查询一下 帮我检索 搜索一下 联网看看",
    ) || text.starts_with("搜索")
        || text.starts_with("查询");
    let timely = has(
        text,
        "天气 下雨吗 会下雨 会下雪 新闻 股价 汇率 最新消息 最新版本 实时
             热搜 比赛结果 行情 油价 金价",
    ) && (has(
        text,
        "? ？ 吗 多少 怎么 如何 会不 会下 预报 有哪些 什么 帮我看
             告诉我 查 呢 播报 看一眼",
    ) || text.ends_with("的天气")
        || text.ends_with("今天天气")
        || text.ends_with("明天天气"));
    if explicit || timely {
        External::Lookup
    } else {
        External::None
    }
}

#[derive(Default)]
struct SystemRequest {
    hardware: bool,
    apps: bool,
    media: bool,
}

impl SystemRequest {
    fn any(&self) -> bool {
        self.hardware || self.apps || self.media
    }
}

fn requested_system(text: &str) -> SystemRequest {
    if has(
        text,
        "别看 别读 别查 不要看 不要读 不要查 不想让你 不用看 不用查
             不用读 不许 不要再 别再 不要获取 别获取 不允许 不要监控 怎么打开
             如何打开 怎么写 怎么开发 如何开发 怎么选 怎么装 是什么原理
             怎么实现 怎么用 如何使用 推荐 怎么设置 怎么隐藏 如何隐藏 什么是
             的原理",
    ) {
        return SystemRequest::default();
    }
    let inspect = has(
        text,
        "看下 看一下 看看 看一眼 查一下 查查 检查 告诉我 列出 帮我看
             显示一下 报一下 读一下 猜猜 查看 查下",
    );
    let ask = inspect
        || has(
            text,
            "？ ? 吗 多少 怎样 怎么样 如何 什么 哪 卡不卡 高不高 正不正常
             在干嘛 几首 歌名 几款 几台 多高",
        );
    if !ask {
        return SystemRequest::default();
    }
    let metric = has(
        text,
        "占用 使用率 负载 内存 温度 卡不卡 运行状态 硬件状态 性能 用量",
    );
    let device = has(text, "cpu gpu 电脑 硬件 内存 显卡 处理器 机器 系统 占用率");
    let hardware = device
        && (metric || (inspect && has(text, "电脑 cpu gpu 硬件 系统状态")))
        && !has(
            text,
            "为什么 什么是 是什么 正常范围 是什么意思 怎样降低 怎么降低",
        );
    let identifying = has(
        text,
        "什么 哪 几款 几个 在干嘛 列出 清单 列表 开着吗 运行吗 有哪些",
    );
    let apps = (identifying || inspect)
        && (has(
            text,
            "任务栏 前台窗口 我开着 我开了 我在用 我在玩 我在干什么 我在干嘛
             我在做什么 打开了什么 打开了哪些 开了哪些 我正在用 我正在玩 桌面上
             开着什么 开了什么",
        ) || (has(text, "应用 程序 窗口 软件")
            && has(text, "开着 打开了 正在运行 在运行 列出 当前 正在用")))
        && !has(
            text,
            "怎么回事 怎么处理 怎么解决 怎么办 可以做什么 有哪些功能 有什么功能
             你在用",
        );
    let media = has(
        text,
        "在听 我正听 我现在听 我听的是 我在放 在播 放的歌 这首歌 播放的
             播放什么 听的歌 当前播放 这首曲 这首音乐 现在放",
    ) && (inspect
        || has(
            text,
            "哪首 什么歌 什么音乐 在听什么 在播什么 播放什么 谁唱 歌名 曲名
             叫什么 哪一首 听的是谁",
        ))
        && !has(text, "你在听 喜欢吗 好听吗 怎么样 你觉得 歌词是什么意思");
    SystemRequest {
        hardware,
        apps,
        media,
    }
}

pub fn is_system_question(text: &str) -> bool {
    requested_system(&text.to_lowercase()).any()
}

pub fn system_kinds(settings: &AppSettings, text: &str) -> Vec<&'static str> {
    let request = requested_system(&text.to_lowercase());
    [
        (
            settings.system_status_enabled && request.hardware,
            "hardware",
        ),
        (settings.taskbar_apps_enabled && request.apps, "apps"),
        (settings.now_playing_enabled && request.media, "media"),
    ]
    .into_iter()
    .filter_map(|(enabled, kind)| enabled.then_some(kind))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn msg(id: &str, role: &str, text: &str) -> Message {
        Message {
            id: id.into(),
            session: "main".into(),
            role: role.into(),
            content: text.into(),
            trigger_type: "user_text".into(),
            japanese_text: None,
            emotion: None,
            created_at: 1,
            quiz: None,
        }
    }
    #[test]
    fn casual_mentions_do_not_open_system_tools() {
        let settings = AppSettings {
            taskbar_apps_enabled: true,
            system_status_enabled: true,
            now_playing_enabled: true,
            ..Default::default()
        };
        for text in [
            "写程序有点累",
            "这个应用很好用",
            "你在做什么？",
            "你在干什么？",
            "我打开了记事本",
            "我在听音乐",
            "我在听歌呢",
            "我在用电脑，你呢？",
            "这首歌你觉得怎么样？",
            "我想买电脑怎么选？",
            "你会写程序吗？",
            "如何隐藏任务栏？",
            "我现在想学什么是 CPU 占用率",
            "别看我开的窗口好吗",
            "我想知道这个应用怎么开发？",
            "这首歌真好听",
            "不要读取我的 CPU 占用率",
        ] {
            assert!(system_kinds(&settings, text).is_empty(), "{text}");
        }
        assert_eq!(system_kinds(&settings, "我现在开着什么应用？"), ["apps"]);
        assert_eq!(
            system_kinds(&settings, "看看 CPU 占用和我在听哪首歌"),
            ["hardware", "media"]
        );
        assert_eq!(system_kinds(&settings, "电脑卡不卡"), ["hardware"]);
        for content in [
            "我正听什么歌",
            "你能查一下我现在听的是哪首歌吗",
            "我听的是哪一首",
        ] {
            assert_eq!(system_kinds(&settings, content), ["media"]);
            assert!(system_kinds(&AppSettings::default(), content).is_empty());
            assert_eq!(
                Intent::for_turn(&msg("1", "user", content), &[]).external,
                External::None
            );
        }
    }
    #[test]
    fn ordinary_talk_does_not_offer_writes_or_delegate() {
        for text in [
            "以后叫我小白",
            "今天好开心",
            "我没什么安排",
            "不用再提醒我了",
            "别再搜这件事",
            "不要取消提醒",
            "删除一下这段文字",
            "我计划写程序",
            "我在听歌呢",
            "今天的天气真好",
            "我在看新闻",
            "我的播放器挺好用",
            "帮我看看这句话",
            "我已经提醒过他了",
            "不要叫我起床",
            "十分钟后不要提醒我",
            "怎么设置明天的提醒？",
            "帮我查一下我的待办清单",
            "看看 CPU 占用",
            "帮我查查我在听什么歌",
        ] {
            let intent = Intent::for_turn(&msg("1", "user", text), &[]);
            assert!(
                !intent.create && intent.external == External::None,
                "{text}"
            );
        }
        let cancel = Intent::for_turn(&msg("1", "user", "取消明天下午的提醒"), &[]);
        assert!(cancel.cancel && cancel.list && !cancel.create);
        assert!(
            Intent::for_turn(&msg("1", "user", "帮我查明天的天气"), &[]).external
                == External::Lookup
        );
        assert!(Intent::for_turn(&msg("1", "user", "明天早上8点喊我起床"), &[]).create);
    }
    #[test]
    fn time_clarification_is_local_to_the_previous_exchange() {
        let mut history = vec![
            msg("1", "user", "记得提醒我晒衣服"),
            msg("2", "assistant", "什么时候提醒你？"),
        ];
        let user = msg("3", "user", "明天下午三点");
        assert!(Intent::for_turn(&user, &history).create);
        history[1].created_at = -700_000;
        assert!(!Intent::for_turn(&user, &history).create);
    }

    #[test]
    fn routes_explicit_actions_and_factual_questions_to_their_own_tools() {
        for text in [
            "十分钟后提醒喝水",
            "帮我记一个待办，明天上午八点晒衣服",
            "明天叫我起床",
            "设个提醒",
        ] {
            assert!(
                Intent::for_turn(&msg("1", "user", text), &[]).create,
                "{text}"
            );
        }
        for (text, expected) in [
            ("帮我用 MCP 播放音乐", External::Mcp),
            ("联网搜一下今天的天气", External::Web),
            ("明天会下雨吗", External::Lookup),
            ("看看我现在的任务栏", External::None),
            ("别联网查天气了", External::None),
        ] {
            assert_eq!(
                Intent::for_turn(&msg("1", "user", text), &[]).external,
                expected,
                "{text}"
            );
        }
        assert!(!Intent::for_turn(&msg("1", "user", "我计划周末看书"), &[]).list);
    }

    #[test]
    fn repeat_requires_a_time_period_or_explicit_repeat_request() {
        for text in [
            "每30分钟提醒我站起来",
            "每 20 分钟叫我休息",
            "每两个小时提醒我看看远处",
            "每半小时提醒我喝水",
            "给我设置一个循环提醒",
        ] {
            assert!(
                Intent::for_turn(&msg("1", "user", text), &[]).repeat,
                "{text}"
            );
        }
        for text in [
            "明早提醒我检查每个文件",
            "帮我设置闹钟，起床后记得重复练习",
            "明天八点提醒我复习每个单词",
            "明天提醒我每天都要看的节目，只提醒这次",
        ] {
            let intent = Intent::for_turn(&msg("1", "user", text), &[]);
            assert!(intent.create && !intent.repeat, "{text}");
        }
    }

    #[test]
    fn queries_and_topic_preferences_never_enable_writes() {
        for text in [
            "明天还有哪些提醒？",
            "查下我的闹钟明天几点响",
            "别再提醒我喝水了",
            "我不需要你提醒我",
            "不用再提醒我了",
            "不要取消提醒",
        ] {
            let intent = Intent::for_turn(&msg("1", "user", text), &[]);
            assert!(!intent.create && !intent.cancel, "{text}");
        }
        let history = [
            msg("1", "user", "每天提醒我上课"),
            msg("2", "assistant", "好的，几点提醒你？"),
        ];
        assert!(Intent::for_turn(&msg("3", "user", "早上八点"), &history).repeat);
        assert!(!Intent::for_turn(&msg("3", "user", "明早八点，就一次"), &history).repeat);
        assert!(!Intent::for_turn(&msg("3", "user", "明早八点提醒我上课"), &[]).repeat);
    }
}
