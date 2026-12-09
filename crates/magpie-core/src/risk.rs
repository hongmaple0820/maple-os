use magpie_contracts::approvals::RiskLevel;

/// Static command & tool risk classifier enforcing `rk >= 2` circuit breakers on wearables/IM.
pub fn classify_command_risk(tool_name: &str, raw_args: &str) -> RiskLevel {
    let tool = tool_name.to_ascii_lowercase();
    let combined = format!("{tool} {}", raw_args.to_ascii_lowercase());

    let critical_patterns = [
        "rm -rf",
        "rm -fr",
        "del /s /q",
        "rmdir /s /q",
        "format ",
        "mkfs",
        "dd if=",
        "drop table",
        "drop database",
        "truncate table",
        "git push --force",
        "git push -f",
        "git reset --hard",
        "chmod 777",
        "| sh",
        "| bash",
        "| iex",
    ];
    if critical_patterns.iter().any(|p| combined.contains(p)) {
        return RiskLevel::Critical;
    }

    let high_patterns = [
        ".env",
        "secrets/",
        "sudo ",
        "shutdown",
        "reboot",
        "reg delete",
        "taskkill /f",
        "passwd",
        "id_rsa",
    ];
    if high_patterns.iter().any(|p| combined.contains(p)) {
        return RiskLevel::High;
    }

    let medium_tools = [
        "bash",
        "sh",
        "powershell",
        "cmd",
        "run_command",
        "terminal",
        "write",
        "edit",
        "patch",
        "delete",
    ];
    if medium_tools.iter().any(|t| tool.contains(t)) {
        return RiskLevel::Medium;
    }

    RiskLevel::Low
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risk_classifier_flags_destructive_and_secret_commands_high_or_critical() {
        assert_eq!(
            classify_command_risk("Bash", r#"{"command":"git push --force origin main"}"#),
            RiskLevel::Critical
        );
        assert_eq!(
            classify_command_risk("Write", r#"{"path":".env.production"}"#),
            RiskLevel::High
        );
        assert_eq!(
            classify_command_risk("Bash", r#"{"command":"npm test"}"#),
            RiskLevel::Medium
        );
        assert_eq!(
            classify_command_risk("read_file", r#"{"path":"README.md"}"#),
            RiskLevel::Low
        );
    }
}
