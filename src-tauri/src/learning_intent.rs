//! 只解析可以在本地确认的学习请求。格式与权限分开校验，闲聊不能误改词本。
use crate::{
    db::WordItem,
    learning_store::{Edit, Profile},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intent {
    Progress,
    Guide,
    Preferences,
    ShowPreferences,
    Mark(&'static str),
    Archive,
    Restore,
    Add,
    Edit,
    Organize,
    Auto,
}

pub fn has(text: &str, phrases: &str) -> bool {
    phrases
        .split_ascii_whitespace()
        .any(|key| text.contains(key))
}

fn japanese(text: &str) -> bool {
    has(text, "日语 日文 假名 和语 和製漢語")
        || text.chars().any(|ch| matches!(ch,'ぁ'..='ゖ'|'ァ'..='ヺ'))
}

/// 混合会话也可能在学别的科目。明确提到其他语言或课程时不能据此维护日语档案。
pub fn another_subject(text: &str) -> bool {
    !japanese(text) && has(text,
       "英语 英文 雅思 托福 法语 德语 韩语 韩文 西班牙语 俄语 意大利语 葡萄牙语 泰语 阿拉伯语 \
        汉语 语文 数学 物理 化学 历史课 生物课 政治课 地理课 编程学习 编程课 英单词")
}

pub fn learning_text(text: &str) -> bool {
    !another_subject(text)
        && (japanese(text)
            || has(
                text,
                "单词 生词 词表 词库 词本 词组 词条 这个词 那个词 这些词 新词 词汇 例句 发音 读音 \
         拼写 释义 汉字读 复习 出题 掌握度 错题 背词 学习偏好 学习节奏 练习重点 学习进度 \
         学习记录 学习内容 学习计划 学习建议 学习安排 学习状况 练习计划 词义 学习状态 \
         学习情况 学了几个 学过的 学到的 学了多少 学了什么 这道题 刚才的题",
            ))
}

const ARCHIVE: &str = "删除 删掉 删去 移除 移到回收站 扔掉 删了 去掉 不学这个";
const ADD: &str = "加进 加到 加入 添加 新增 收进 收录 存到 存进 记到 放进 放到 收到词本 记入 建一组 补充新词 扩充 录入 加个词 准备一组";
const UPDATE: &str =
    "补上 补充 补全 修改 改成 改为 更正 纠正 加一句 配个例句 配例句 加例句 加上例句 写个例句";
const ORGANIZE: &str = "整理 归纳 梳理 复盘 清理 去重 合并 精简 更新词本 维护词本 制作词表";
const RESTORE: &str = "恢复 还原 从回收站找回 捡回来 加回来";
const PREFERENCE: &str = "多练 多考 多出 少出 少练 少学 少一些 少一点 只练 优先 侧重 重点练 我希望 我喜欢 我更想 偏好 调慢 慢一点 慢点 快一点 快点 轻松点 节奏 每日 每天 每天上限 练习重点 不学新词 不要新词 不出新词 不要出新词 暂停新词 只复习";

fn clauses(text: &str) -> impl Iterator<Item = &str> {
    text.split(['，', ',', '。', '！', '!', '；', ';', '\n'])
}

pub fn forbids(text: &str, action: &str) -> bool {
    let (terms, exception) = match action {
        "archive" => (
            "删 移除 去掉 扔掉 回收站 清理",
            "保留所有 全部保留 不删除 不移除 只添加 只新增 只修改 只补充 只改",
        ),
        "edit" => (
            "改 更新 覆盖 补例句",
            "保持原样 不修改 只添加 只新增 只删除",
        ),
        "add" => (
            "加 新增 补充 收录",
            "不添加 不新增 不加入 只修改 只删除 只改",
        ),
        "restore" => (RESTORE, "不恢复"),
        "organize" => (ORGANIZE, "不整理"),
        "mark" => ("标 记为 重置", "不标记"),
        "preferences" => ("改 调整 记录 更新", "只添加 只新增 只删除 只修改词条"),
        _ => return true,
    };
    has(text, exception)
        || clauses(text).any(|c| {
            has(c, terms)
                && has(
                    c,
                    "不要 不准 不许 不用 无需 别 禁止 不能 不会帮我 不需要 暂不 先不 不想让",
                )
        })
}

pub fn preference_signal(text: &str) -> bool {
    has(text,PREFERENCE) && has(text,
        "练 复习 学习 背词 单词 词本 词汇 新词 生词 例句 读音 假名 释义 发音 拼写 词义 教我 教学")
        && !has(text,"提醒 闹钟 吗 ？ ? 多少 怎么样 是什么 如何 查看 告诉我")
        && !forbids(text,"preferences")
}

pub fn classify(text: &str) -> Option<Intent> {
    if another_subject(text) {
        return None;
    }
    if has(
        text,
        "取消提醒 删除提醒 删除待办 取消闹钟 代码里 怎么实现 这句话翻译 翻译这句话 \
         怎么删除 如何删除 怎么添加 要怎么加 如何添加 怎样删除 怎么移除 如何移除 \
         怎么恢复 如何恢复 如果 假如 试想 怎样才能 怎么整理 如何整理 为什么整理",
    ) {
        return None;
    }
    let study = learning_text(text);
    let relative = has(text, "这个 刚才的 上一个 这题 上一题 刚刚的 那个");
    let quoted = has(text, "「 『 “ 《 \"");
    if (study || relative || quoted)
        && !forbids(text, "mark")
        && !has(text, "别改 不要改 不要记 怎么说 翻译成 不要删 别删")
    {
        let grade = if has(
            text,
            "没记住 没有记住 记不住 忘掉了 又忘了 不记得 还不会 记不得 没掌握 未掌握 不会了",
        ) {
            Some("forgotten")
        } else if has(text, "有点印象 勉强记得 不太熟 记得不牢 不太记得 还不熟")
        {
            Some("shaky")
        } else if has(text, "标为未学 标成未学 重置掌握度 重新学这个词") {
            Some("unlearned")
        } else if has(
            text,
            "我记住了 我已经记住 这个我会了 已经会了 我掌握了 已掌握 已经掌握 学会了 我会了 记熟了",
        ) {
            Some("mastered")
        } else {
            None
        };
        if let Some(grade) = grade {
            if !has(text, "多少 哪些 吗 ？ ? 几个 全部 所有 不要删除") {
                return Some(Intent::Mark(grade));
            }
        }
    }
    if study
        && has(
            text,
            "学习偏好 学习节奏 每天几个 每日新词 练习重点 每天学几个",
        )
        && (has(
            text,
            "看看 查看 告诉我 是什么 怎么样 多少 几个 目前 现在 记得吗 吗 ？ ?",
        ) || text.trim() == "学习偏好")
        && !has(text, "调整 改为 将 改成 设为 更新 整理")
    {
        return Some(Intent::ShowPreferences);
    }
    if study && has(text,"进度 学了多少 学了几个 学了什么 掌握了几个 掌握了多少 还剩多少 复习情况 学习情况 正确率 错了几题 下次复习 接下来练什么 哪些没掌握 学习状态")
        && !has(text,"整理 制定 分析 总结"){
        return Some(Intent::Progress);
    }
    if has(text,"提醒 闹钟 待办 定时 取消日程 任务清单 翻译成 怎么说 怎样操作 能删吗 可以删吗 删了吗 删了哪些 恢复了吗") {
        return None;
    }
    let target = study || quoted || relative;
    if study && has(text,"学习计划 复习计划 学习进度 学习建议 学习安排 学习状况 学习情况 复习安排 复习建议 练习计划")
        && has(text,"制定 制订 安排 规划 分析 总结 做一个 做个 一份 给点 给我 帮我")
        && !has(text,"不要 不用 别 无需 不想 禁止") {
        return Some(Intent::Guide);
    }
    // “整理词本，但不要删词”可以整理，删除权限由同一个规则在提交时再次收紧。
    if (study || has(text, "这组词 今天学的 这几个词"))
        && has(text, ORGANIZE)
        && !forbids(text, "organize")
    {
        return Some(Intent::Organize);
    }
    if has(
        text,
        "？ ? 吗 了没 怎么做 可不可以 能不能 是否 删除后 删除过 曾经删 之前删",
    ) {
        return None;
    }
    if (target || text.contains("回收站")) && has(text, RESTORE) && !forbids(text, "restore") {
        return Some(Intent::Restore);
    }
    if target && has(text, ARCHIVE) && !forbids(text, "archive") {
        return Some(Intent::Archive);
    }
    if (study || quoted) && has(text, ADD) && !forbids(text, "add") {
        return Some(Intent::Add);
    }
    if study
        && has(text, "新词上限 偏好 练习重点 每天 每日 节奏")
        && has(text, "改成 改为 设为 调整")
        && !forbids(text, "preferences")
    {
        return Some(Intent::Preferences);
    }
    if study && has(text, UPDATE) && !forbids(text, "edit") {
        return Some(Intent::Edit);
    }
    if study && preference_signal(text) && !has(text, "不要保存 别保存 不要记 别记") {
        return Some(Intent::Preferences);
    }
    None
}

fn parse_count(s: &str) -> Option<i64> {
    if let Ok(n) = s.parse::<i64>() {
        return Some(n);
    }
    let unit = |s: &str| match s {
        "零" => Some(0),
        "一" => Some(1),
        "两" | "二" => Some(2),
        "三" => Some(3),
        "四" => Some(4),
        "五" => Some(5),
        "六" => Some(6),
        "七" => Some(7),
        "八" => Some(8),
        "九" => Some(9),
        _ => None,
    };
    if let Some((a, b)) = s.split_once('十') {
        let tens = if a.is_empty() { 1 } else { unit(a)? };
        let ones = if b.is_empty() { 0 } else { unit(b)? };
        return Some(tens * 10 + ones);
    }
    unit(s)
}

/// 数字必须紧邻新词数量单位，避免把 N5、课号、时间或例句数当成每日上限。
fn daily_count(text: &str) -> Option<i64> {
    let plain: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '０'..='９' => char::from(b'0' + (c as u32 - '０' as u32) as u8),
            _ => c,
        })
        .collect();
    for (at, c) in plain.char_indices() {
        let number = |c: char| c.is_ascii_digit() || "一二两三四五六七八九十零".contains(c);
        if !number(c)
            || plain[..at]
                .ends_with(|c: char| number(c) || c.is_ascii_alphabetic() || c == '.' || c == '-')
        {
            continue;
        }
        let rest = plain[at..].trim_start_matches(number);
        let remaining = rest.strip_prefix(['个', '组']).unwrap_or(rest);
        if ["生词", "新词", "单词", "新单词", "词汇"]
            .iter()
            .any(|s| remaining.starts_with(s))
            || (rest.starts_with('个')
                && has(
                    &plain[..at],
                    "新词上限 新词改为 每天的新词 每日新词 每天新词 每天单词 每日单词",
                ))
        {
            return parse_count(&plain[at..plain.len() - rest.len()]);
        }
    }
    None
}

pub fn profile_patch(text: &str, profile: &Profile) -> Option<Edit> {
    let mut focus = None;
    for phrase in clauses(text) {
        let preference = if has(phrase, "均衡 都练 轮换 平衡") {
            Some("balanced")
        } else if has(phrase, "读音 假名 发音") {
            Some("reading")
        } else if has(phrase, "拼写 写法") {
            Some("spelling")
        } else if has(phrase, "释义 中文意思 词义") {
            Some("meaning")
        } else {
            None
        };
        if has(phrase, "少练 少出 少考 不练 不考 别练 不要练 不要考") {
            if preference == Some(profile.focus.as_str()) && focus.is_none() {
                focus = Some("balanced");
            }
        } else if preference.is_some() {
            focus = preference;
        }
    }
    let pace = if has(text, "慢点 慢一些 慢一点 轻松 放慢 调慢 降低频率") {
        Some("gentle")
    } else if has(text, "快点 快一些 快一点 紧凑 加快 密集 高频") {
        Some("intensive")
    } else if has(text, "正常节奏 适中 默认节奏") {
        Some("normal")
    } else {
        None
    };
    let daily_new = if has(
        text,
        "不要新词 不出新词 不要出新词 不学新词 暂停新词 只复习",
    ) {
        Some(0)
    } else if has(text, "新词 生词 单词") {
        daily_count(text).or_else(||{
            let request=clauses(text).find(|c|has(c,"新词 生词 单词") &&
                has(c,"少学 少出 少安排 减少 降低 少一点 少一些 多学 多出 多安排 增加 多一点 多一些"))?;
            if has(request,"少 减少 降低") {
                Some(if profile.daily_new==0 {0} else {(profile.daily_new/2).max(1)})
            } else {
                Some((profile.daily_new+2).min(30))
            }
        })
    } else {
        None
    };
    if focus.is_none() && pace.is_none() && daily_new.is_none() {
        return None;
    }
    Some(Edit::Preferences {
        focus: focus.map(str::to_string),
        pace: pace.map(str::to_string),
        daily_new,
        interests: None,
        notes: None,
        auto_organize: None,
    })
}

pub fn split_add(text: &str) -> Option<Edit> {
    let parts: Vec<_> = text.split(['|', '｜', '\t']).map(str::trim).collect();
    if !matches!(parts.len(), 3 | 5) {
        return None;
    }
    let word = parts[0]
        .rsplit([' ', '：', ':', '，'])
        .find(|s| !s.is_empty())?;
    let word = ["添加单词", "新增单词", "加入单词", "新增", "添加", "加入"]
        .iter()
        .find_map(|prefix| word.strip_prefix(prefix))
        .unwrap_or(word);
    if word.is_empty() || word.chars().count() > 40 {
        return None;
    }
    Some(Edit::Add {
        word: word.into(),
        kana: parts[1].into(),
        meaning: parts[2].into(),
        example: parts.get(3).copied().unwrap_or_default().into(),
        example_zh: parts.get(4).copied().unwrap_or_default().into(),
    })
}

/// 显式引用始终优先。只允许命中一个完整词，避免把“水曜日”误认成“水”。
fn named(text: &str, term: &str) -> bool {
    if term.is_empty() {
        return false;
    }
    text.match_indices(term).any(|(pos, _)| {
        let before = &text[..pos];
        let after = &text[pos + term.len()..];
        let boundary = |ch: char| ch.is_whitespace() || "。！？、，,：:！!？?；;".contains(ch);
        (before.is_empty()
            || before.ends_with(boundary)
            || [
                "把",
                "将",
                "词",
                "词条",
                "生词",
                "词汇",
                "词本里的",
                "词本中的",
                "删除",
                "移除",
                "还原",
                "恢复",
                "删掉",
                "去掉",
                "标记",
                "给",
                "修改",
                "补充",
            ]
            .iter()
            .any(|s| before.ends_with(s)))
            && (after.is_empty()
                || after.starts_with(boundary)
                || [
                    "这个词",
                    "这一个词",
                    "的例句",
                    "的释义",
                    "这个单词",
                    "我会了",
                    "我已经",
                    "已经掌握",
                    "我记住",
                    "还不会",
                    "标为",
                    "标成",
                    "移除",
                    "删掉",
                    "删除",
                    "移到",
                    "吧",
                    "了",
                ]
                .iter()
                .any(|s| after.starts_with(s)))
    })
}

pub fn selected<'a>(text: &str, words: &'a [WordItem], recent: Option<i64>) -> Vec<&'a WordItem> {
    let pieces = text
        .split(['「', '」', '『', '』', '“', '”', '"', '《', '》'])
        .collect::<Vec<_>>();
    if pieces.len() > 1 {
        if pieces.len() % 2 == 0 {
            return Vec::new();
        }
        let quoted = pieces
            .iter()
            .skip(1)
            .step_by(2)
            .map(|s| s.trim())
            .collect::<Vec<_>>();
        return words
            .iter()
            .filter(|w| quoted.contains(&w.word.as_str()) || quoted.contains(&w.kana.as_str()))
            .collect();
    }
    let found: Vec<_> = words
        .iter()
        .filter(|w| named(text, &w.word) || named(text, &w.kana))
        .collect();
    if found.is_empty()
        && has(
            text,
            "这个词 刚才的词 这道题 上一题 上一个词 刚刚的词 这个我 这题 这个还 那个词",
        )
    {
        return words.iter().filter(|w| Some(w.id) == recent).collect();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_subjects_are_not_automatically_japanese_material() {
        for text in [
            "帮我添加三个英语单词",
            "删除法语单词「猫」",
            "我喜欢德语例句",
            "帮我安排数学复习计划",
            "帮我在后台整理编程学习内容",
        ] {
            assert!(!learning_text(text), "{text}");
            assert_eq!(classify(text), None, "{text}");
        }
        assert!(learning_text("「英語」用日语怎么说？"));
        assert!(learning_text("今日は数学の授業があります。"));
    }

    #[test]
    fn commands_respect_scope_and_negation() {
        for text in [
            "不要把单词「猫」删掉",
            "请别将「雨」移除",
            "我没让你删除待办里的日语词条",
            "现在可以删除「猫」吗？",
            "如何恢复「子供」",
            "如果我说删掉这个词，你会怎么做",
            "我喜欢看日语动画",
            "别把上一个词标为未学",
            "不要把这段加进词本",
            "明天提醒我复习单词",
        ] {
            assert_eq!(classify(text), None, "{text}");
        }
        assert_eq!(classify("「駅」我会了"), Some(Intent::Mark("mastered")));
        let request = "帮我整理词本，但不要把旧词移除";
        assert_eq!(classify(request), Some(Intent::Organize));
        assert!(forbids(request, "archive"));
        assert!(!forbids(request, "edit"));
        assert!(forbids("整理词本，只添加新词", "edit"));
    }

    #[test]
    fn only_word_counts_adjust_daily_budget() {
        for (text, value) in [
            ("N5 每天学十五个新词", Some(15)),
            ("每天 8 点学 ２１ 个单词，给2个例句", Some(21)),
            ("第4课每天只学两个新词", Some(2)),
            ("每日新词上限改成30个", Some(30)),
            ("每天0个新词", Some(0)),
            ("每天十个生词", Some(10)),
            ("每天学十二个日语句子", None),
            ("每天的 N5 词汇", None),
            ("每天学新词，每个词2个例句", None),
        ] {
            assert_eq!(daily_count(text), value, "{text}");
        }
    }

    #[test]
    fn explicit_words_win_over_relative_references_and_partial_matches() {
        let entries = [
            ("水", "みず"),
            ("駅", "えき"),
            ("車", "くるま"),
            ("電車", "でんしゃ"),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (word, kana))| WordItem {
            id: i as i64,
            word: word.into(),
            kana: kana.into(),
            ..Default::default()
        })
        .collect::<Vec<_>>();
        let ids = |text: &str| {
            selected(text, &entries, Some(1))
                .iter()
                .map(|w| w.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("删除「車」这个词"), [2]);
        assert_eq!(ids("删除「くるま」"), [2]);
        assert_eq!(ids("删除这个词"), [1]);
        assert_eq!(ids("删除单词電車"), [3]);
        assert!(ids("删除单词水曜日").is_empty());
        assert!(ids("删除「水曜日」这个词").is_empty());
        assert!(ids("删除单词「水").is_empty());
        assert_eq!(ids("删除「水」和「駅」"), [0, 1]);
    }
}
