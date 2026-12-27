//! 待办与提醒。每次认领拥有独立的尝试序号，消息和下一次计划只允许当前认领者一起提交。
use crate::db::{insert_message, Message, Todo};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

const LEASE_MS: i64 = 120_000;

#[derive(Debug, Clone)]
pub struct DueReminder {
    pub occurrence_id: String,
    pub todo_id: String,
    pub title: String,
    pub scheduled_at_utc: i64,
    attempt: i64,
}

pub fn create_todo(
    conn: &mut Connection,
    title: &str,
    due_at_utc: i64,
    timezone: &str,
    source_message_id: Option<&str>,
    repeat_interval_minutes: Option<i64>,
) -> rusqlite::Result<Todo> {
    let title = title.trim();
    if title.is_empty() || repeat_interval_minutes.is_some_and(|n| !(1..=525_600).contains(&n)) {
        return Err(rusqlite::Error::InvalidParameterName(
            "待办标题或循环间隔无效".into(),
        ));
    }
    let now = chrono::Utc::now().timestamp_millis();
    let todo = Todo {
        id: uuid::Uuid::new_v4().to_string(),
        title: title.to_string(),
        due_at_utc,
        timezone: timezone.to_string(),
        status: "pending".into(),
        repeat_interval_minutes,
        created_at: now,
    };
    let occurrence_id = uuid::Uuid::new_v4().to_string();
    let tx = conn.transaction()?;
    tx.execute("INSERT INTO todos(id,title,due_at_utc,timezone,status,source_message_id,created_at,updated_at,repeat_interval_minutes) VALUES(?,?,?,?,?,?,?,?,?)", params![todo.id, todo.title, todo.due_at_utc, todo.timezone, todo.status, source_message_id, now, now, todo.repeat_interval_minutes])?;
    tx.execute("INSERT INTO reminder_occurrences(id,todo_id,scheduled_at_utc,status) VALUES(?,?,?,'pending')", params![occurrence_id, todo.id, due_at_utc])?;
    tx.commit()?;
    Ok(todo)
}

/// 删除待办：标记为 deleted，并清掉未交付的提醒 occurrence。
pub fn delete_todo(conn: &mut Connection, id: &str) -> rusqlite::Result<bool> {
    let now = chrono::Utc::now().timestamp_millis();
    let tx = conn.transaction()?;
    let changed = tx.execute(
        "UPDATE todos SET status='deleted',updated_at=? WHERE id=? AND status='pending'",
        params![now, id],
    )?;
    if changed == 0 {
        return Ok(false);
    }
    tx.execute(
        "DELETE FROM reminder_occurrences WHERE todo_id=? AND status IN ('pending','claimed')",
        params![id],
    )?;
    tx.commit()?;
    Ok(true)
}

pub fn list_pending_todos(conn: &Connection) -> rusqlite::Result<Vec<Todo>> {
    let mut stmt = conn.prepare("SELECT id,title,due_at_utc,timezone,status,repeat_interval_minutes,created_at FROM todos WHERE status='pending' ORDER BY due_at_utc, id LIMIT 100")?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Todo {
                id: r.get(0)?,
                title: r.get(1)?,
                due_at_utc: r.get(2)?,
                timezone: r.get(3)?,
                status: r.get(4)?,
                repeat_interval_minutes: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?
        .collect();
    rows
}

pub fn claim_due_reminder(
    conn: &mut Connection,
    now: i64,
) -> rusqlite::Result<Option<DueReminder>> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found = tx
        .query_row(
            "SELECT o.id, t.id, t.title, o.scheduled_at_utc, o.attempt_count + 1
         FROM reminder_occurrences o JOIN todos t ON t.id=o.todo_id
         WHERE t.status='pending' AND o.scheduled_at_utc<=?1
           AND (o.status='pending' OR (o.status='claimed' AND o.lease_until<=?1))
         ORDER BY o.scheduled_at_utc, o.rowid LIMIT 1",
            [now],
            |r| {
                Ok(DueReminder {
                    occurrence_id: r.get(0)?,
                    todo_id: r.get(1)?,
                    title: r.get(2)?,
                    scheduled_at_utc: r.get(3)?,
                    attempt: r.get(4)?,
                })
            },
        )
        .optional()?;
    if let Some(item) = &found {
        tx.execute(
            "UPDATE reminder_occurrences SET status='claimed', attempt_count=?, lease_until=? WHERE id=?",
            params![item.attempt, now.saturating_add(LEASE_MS), item.occurrence_id],
        )?;
    }
    tx.commit()?;
    Ok(found)
}

/// 按原始节拍直接跳过离线期间的次数，避免长时间离线后逐次推进或溢出。
fn next_due(scheduled_at: i64, minutes: i64, now: i64) -> rusqlite::Result<i64> {
    let step = i128::from(minutes) * 60_000;
    if step <= 0 {
        return Err(rusqlite::Error::InvalidQuery);
    }
    let start = i128::from(scheduled_at);
    let elapsed = (i128::from(now) - start).max(0);
    i64::try_from(start + (elapsed / step + 1) * step).map_err(|_| rusqlite::Error::InvalidQuery)
}

/// 返回 false 表示生成期间用户已删除待办，或租约到期后已有其他认领者；调用方不得再推送。
pub fn deliver_reminder(
    conn: &mut Connection,
    item: &DueReminder,
    message: &Message,
    error: Option<&str>,
) -> rusqlite::Result<bool> {
    let now = chrono::Utc::now().timestamp_millis();
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let changed = tx.execute(
        "UPDATE reminder_occurrences SET status='delivered', delivered_at=?, lease_until=NULL, last_error=?
         WHERE id=? AND todo_id=? AND status='claimed' AND attempt_count=?
           AND EXISTS(SELECT 1 FROM todos WHERE id=reminder_occurrences.todo_id AND status='pending')",
        params![now, error, item.occurrence_id, item.todo_id, item.attempt],
    )?;
    if changed == 0 {
        return Ok(false);
    }
    insert_message(&tx, message)?;
    let repeat: Option<i64> = tx.query_row(
        "SELECT repeat_interval_minutes FROM todos WHERE id=?",
        [&item.todo_id],
        |r| r.get(0),
    )?;
    if let Some(minutes) = repeat.filter(|v| *v > 0) {
        let next_due = next_due(item.scheduled_at_utc, minutes, now)?;
        tx.execute(
            "UPDATE todos SET due_at_utc=?, updated_at=? WHERE id=?",
            params![next_due, now, item.todo_id],
        )?;
        tx.execute(
            "INSERT INTO reminder_occurrences(id,todo_id,scheduled_at_utc,status) VALUES(?,?,?,'pending')",
            params![uuid::Uuid::new_v4().to_string(), item.todo_id, next_due],
        )?;
    } else {
        tx.execute(
            "UPDATE todos SET status='completed', updated_at=? WHERE id=?",
            params![now, item.todo_id],
        )?;
    }
    tx.commit()?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_stays_on_grid_even_after_a_long_pause() {
        assert_eq!(next_due(10, 1, 10).unwrap(), 60_010);
        assert_eq!(next_due(10, 1, 60_010).unwrap(), 120_010);
        assert_eq!(
            next_due(10, 1, 6_000_000_000_011).unwrap(),
            6_000_000_060_010
        );
        assert!(next_due(i64::MAX, 1, i64::MAX).is_err());
        assert!(next_due(0, 0, 0).is_err());
    }
}
