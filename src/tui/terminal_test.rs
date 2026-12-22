use super::*;

#[test]
fn test_terminal_restore_helper_idempotent() {
    restore_terminal_best_effort();
    restore_terminal_best_effort();
}
