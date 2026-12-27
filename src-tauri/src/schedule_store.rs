//! 随机计划只预订下次时间。只有成功入库的消息计入当日上限，隔离、挂起、取消和网络错误不扣次数。
use crate::db::AppSettings;
use rusqlite::{params, Connection, TransactionBehavior};

fn local_day(now: i64) -> String {
    chrono::DateTime::from_timestamp_millis(now)
        .unwrap_or_default()
        .with_timezone(&chrono::Local)
        .format("%Y-%m-%d")
        .to_string()
}

#[derive(Clone, Copy)]
enum Kind {
    Proactive,
    Review,
}

pub struct Plan {
    kind: Kind,
    enabled: bool,
    min_minutes: i64,
    max_minutes: i64,
    limit: i64,
}

impl Plan {
    pub fn proactive(s: &AppSettings) -> Self {
        Self {
            kind: Kind::Proactive,
            enabled: s.proactive_enabled,
            min_minutes: i64::from(s.proactive_min_minutes),
            max_minutes: i64::from(s.proactive_max_minutes),
            limit: i64::from(s.proactive_daily_limit),
        }
    }

    pub fn review(s: &AppSettings) -> Self {
        Self {
            kind: Kind::Review,
            enabled: s.study_enabled && s.study_review_enabled && !s.study_continuous_enabled,
            min_minutes: s.study_review_min_minutes,
            max_minutes: s.study_review_max_minutes,
            limit: s.study_review_daily_limit,
        }
    }

    fn reset(&self, conn: &Connection, now: i64) -> rusqlite::Result<()> {
        let next = if self.enabled {
            let mut min = self.min_minutes.clamp(1, 10_080);
            let mut max = self.max_minutes.clamp(min, 10_080);
            if matches!(self.kind, Kind::Review) {
                let midpoint = min + (max - min) / 2;
                match crate::learning_store::profile(conn)?.pace.as_str() {
                    "gentle" => min = midpoint,
                    "intensive" => max = midpoint,
                    _ => {}
                }
            }
            Some(now.saturating_add(rand::random_range(min..=max) * 60_000))
        } else {
            None
        };
        let sql = match self.kind {
            Kind::Proactive => "UPDATE scheduler_state SET next_proactive_at=? WHERE id=1",
            Kind::Review => "UPDATE study_scheduler_state SET next_review_at=? WHERE id=1",
        };
        conn.execute(sql, [next])?;
        Ok(())
    }

    pub fn claim(&self, conn: &mut Connection, now: i64, blocked: bool) -> rusqlite::Result<bool> {
        if !self.enabled {
            return Ok(false);
        }
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let select = match self.kind {
            Kind::Proactive => "SELECT next_proactive_at,proactive_day,proactive_count FROM scheduler_state WHERE id=1",
            Kind::Review => "SELECT next_review_at,review_day,review_count FROM study_scheduler_state WHERE id=1",
        };
        let (next, day, count): (Option<i64>, Option<String>, i64) =
            tx.query_row(select, [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        if next.is_some_and(|t| t > now)
            || (day.as_deref() == Some(&local_day(now)) && count >= self.limit)
        {
            return Ok(false);
        }
        self.reset(&tx, now)?;
        tx.commit()?;
        Ok(next.is_some() && !blocked)
    }

    /// 在消息事务内再次校验总量，跨日时由第一条实际投递的消息重置。
    pub fn record_delivery(&self, conn: &Connection, now: i64) -> rusqlite::Result<bool> {
        if !self.enabled {
            return Ok(false);
        }
        let sql = match self.kind {
            Kind::Proactive => {
                "UPDATE scheduler_state SET proactive_day=?1,
                proactive_count=CASE WHEN proactive_day=?1 THEN proactive_count+1 ELSE 1 END
                WHERE id=1 AND (proactive_day IS NOT ?1 OR proactive_count < ?2)"
            }
            Kind::Review => {
                "UPDATE study_scheduler_state SET review_day=?1,
                review_count=CASE WHEN review_day=?1 THEN review_count+1 ELSE 1 END
                WHERE id=1 AND (review_day IS NOT ?1 OR review_count < ?2)"
            }
        };
        Ok(conn.execute(sql, params![local_day(now), self.limit])? == 1)
    }
}

pub fn reset_proactive_schedule(
    conn: &Connection,
    settings: &AppSettings,
    now: i64,
) -> rusqlite::Result<()> {
    Plan::proactive(settings).reset(conn, now)
}

pub fn reset_study_schedule(
    conn: &Connection,
    settings: &AppSettings,
    now: i64,
) -> rusqlite::Result<()> {
    Plan::review(settings).reset(conn, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipped_and_failed_deliveries_replan_without_spending_daily_budget() {
        let mut conn = crate::db::open(std::path::Path::new(":memory:")).unwrap();
        let plan = Plan::proactive(&AppSettings {
            proactive_enabled: true,
            proactive_min_minutes: 1,
            proactive_max_minutes: 1,
            proactive_daily_limit: 1,
            ..Default::default()
        });
        assert!(!plan.claim(&mut conn, 0, false).unwrap());
        assert!(!plan.claim(&mut conn, 60_000, true).unwrap());
        assert!(!plan.claim(&mut conn, 60_001, false).unwrap());
        assert!(plan.claim(&mut conn, 120_000, false).unwrap());
        assert!(plan.claim(&mut conn, 180_000, false).unwrap());
        assert!(plan.record_delivery(&conn, 180_000).unwrap());
        assert!(!plan.record_delivery(&conn, 180_001).unwrap());
        assert!(!plan.claim(&mut conn, 240_000, false).unwrap());
        assert!(plan.claim(&mut conn, 86_400_000, false).unwrap());
        assert!(plan.record_delivery(&conn, 86_400_000).unwrap());
    }
}
