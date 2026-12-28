//! 通用「系统交互会话」保护（原生文件选择框 / 系统截图 / 保存对话框共用）。
//!
//! 系统面板或截图覆盖层抢走焦点是正常现象：这段时间里启动台不能因为失焦而隐藏
//! （会把面板/覆盖层一起带走或让随后的结果回不来），热键 toggle 也要让路。
//! 旧实现把这份保护写在 `dialog` 模块里；现在抽成独立计数器，所有系统交互统一复用：
//! - `begin()`：可嵌套（文件选择框 / 保存框）；
//! - `try_begin_exclusive()`：独占（截图进行中禁止并发再开截图或弹面板）；
//! - `is_active()`：失焦隐藏、`window.hide`、热键 toggle 都读它避让。

use std::sync::atomic::{AtomicUsize, Ordering};

static ACTIVE: AtomicUsize = AtomicUsize::new(0);

/// 系统交互会话守卫：创建时登记，Drop 时自动注销（异常/panic 也能恢复）。
pub struct InteractionGuard;

impl Drop for InteractionGuard {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// 当前是否有任何系统交互进行中。
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::SeqCst) > 0
}

/// 进入一个可嵌套的系统交互会话。
pub fn begin() -> InteractionGuard {
    ACTIVE.fetch_add(1, Ordering::SeqCst);
    InteractionGuard
}

/// 独占进入：已有任何会话（面板或截图）时返回 None，用于禁止重复截图。
pub fn try_begin_exclusive() -> Option<InteractionGuard> {
    ACTIVE
        .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst)
        .ok()
        .map(|_| InteractionGuard)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard};

    /// 测试共享全局计数器，串行执行避免并行用例互相干扰
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn serial() -> MutexGuard<'static, ()> {
        TEST_LOCK.lock().unwrap_or_else(|err| err.into_inner())
    }

    #[test]
    fn nested_guards_keep_active_until_last_drop() {
        let _serial = serial();
        assert!(!is_active());
        let outer = begin();
        let inner = begin();
        assert!(is_active());
        drop(inner);
        assert!(is_active(), "仍有一个面板开着");
        drop(outer);
        assert!(!is_active());
    }

    #[test]
    fn exclusive_guard_rejects_concurrent_system_interaction() {
        let _serial = serial();
        let first = try_begin_exclusive().expect("首次独占应成功");
        assert!(is_active());
        assert!(try_begin_exclusive().is_none(), "已有系统交互时不得再开第二个");
        let inner = begin();
        drop(first);
        assert!(is_active(), "可嵌套 guard 仍持有时不能释放");
        drop(inner);
        assert!(!is_active());
        let again = try_begin_exclusive().expect("全部释放后可再次独占");
        drop(again);
        assert!(!is_active());
    }
}
