//! 审计哈希链。
//!
//! 技术文档 §9.4 / §8.4：审计事件追加写，`prev_hash` 构成防篡改链；
//! 记录连接、断开、鉴权失败、权限变更、文件传输、录制、唤醒、设置变更、设备解绑。
//! 不记录画面、剪贴板内容与文件内容。

use sha2::{Digest, Sha256};

use lited_protocol::message::AuditEvent;

/// 链校验失败的原因。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuditChainError {
    #[error("第 {index} 条事件的 prev_hash 与前一条不匹配")]
    PrevMismatch { index: usize },
    #[error("第 {index} 条事件的哈希被篡改")]
    HashMismatch { index: usize },
}

/// 追加写的审计链。
#[derive(Debug, Clone)]
pub struct AuditChain {
    events: Vec<AuditEvent>,
    head: String,
}

impl Default for AuditChain {
    fn default() -> Self {
        Self::new()
    }
}

impl AuditChain {
    /// 创世哈希（全零）。
    pub const GENESIS: &'static str =
        "0000000000000000000000000000000000000000000000000000000000000000";

    pub fn new() -> Self {
        Self { events: Vec::new(), head: Self::GENESIS.to_string() }
    }

    pub fn events(&self) -> &[AuditEvent] {
        &self.events
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn head(&self) -> &str {
        &self.head
    }

    /// 追加一条审计事件，返回带哈希的事件。
    pub fn append(
        &mut self,
        ts_ms: u64,
        kind: impl Into<String>,
        actor: impl Into<String>,
        detail: impl Into<String>,
    ) -> AuditEvent {
        let mut event = AuditEvent {
            ts_ms,
            kind: kind.into(),
            actor: actor.into(),
            detail: detail.into(),
            hash: String::new(),
            prev_hash: self.head.clone(),
        };
        event.hash = hash_event(&event);
        self.head = event.hash.clone();
        self.events.push(event.clone());
        event
    }

    /// 重算整条链，验证完整性。
    pub fn verify(&self) -> Result<(), AuditChainError> {
        let mut prev = Self::GENESIS.to_string();
        for (index, event) in self.events.iter().enumerate() {
            if event.prev_hash != prev {
                return Err(AuditChainError::PrevMismatch { index });
            }
            if hash_event(event) != event.hash {
                return Err(AuditChainError::HashMismatch { index });
            }
            prev = event.hash.clone();
        }
        Ok(())
    }

    /// 只用于测试：篡改第 index 条的明细，证明链能检测出来。
    #[cfg(test)]
    fn tamper(&mut self, index: usize) {
        if let Some(event) = self.events.get_mut(index) {
            event.detail.push_str("（被篡改）");
        }
    }
}

/// 事件哈希 = SHA-256(prev_hash ‖ ts ‖ kind ‖ actor ‖ detail)。
fn hash_event(event: &AuditEvent) -> String {
    let mut hasher = Sha256::new();
    hasher.update(event.prev_hash.as_bytes());
    hasher.update(event.ts_ms.to_be_bytes());
    hasher.update(event.kind.as_bytes());
    hasher.update([0u8]);
    hasher.update(event.actor.as_bytes());
    hasher.update([0u8]);
    hasher.update(event.detail.as_bytes());
    hex::encode(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain_with_three() -> AuditChain {
        let mut chain = AuditChain::new();
        chain.append(1_700_000_000_000, "session.start", "controller", "连接公司电脑");
        chain.append(1_700_000_001_000, "auth.success", "controller", "临时密码校验通过");
        chain.append(1_700_000_002_000, "permission.change", "controlled", "关闭文件传输");
        chain
    }

    #[test]
    fn chain_verifies_when_untouched() {
        let chain = chain_with_three();
        assert_eq!(chain.len(), 3);
        assert!(chain.verify().is_ok());
        assert_eq!(chain.events()[0].prev_hash, AuditChain::GENESIS);
        assert_eq!(chain.events()[1].prev_hash, chain.events()[0].hash);
    }

    #[test]
    fn detects_tampered_detail() {
        let mut chain = chain_with_three();
        chain.tamper(1);
        assert_eq!(chain.verify(), Err(AuditChainError::HashMismatch { index: 1 }));
    }

    #[test]
    fn detects_deleted_middle_event() {
        let mut chain = chain_with_three();
        chain.events.remove(1);
        assert_eq!(chain.verify(), Err(AuditChainError::PrevMismatch { index: 1 }));
    }

    #[test]
    fn head_advances_with_each_append() {
        let mut chain = AuditChain::new();
        let first = chain.append(1, "session.start", "c", "d");
        assert_eq!(chain.head(), first.hash);
        let second = chain.append(2, "session.end", "c", "d");
        assert_ne!(first.hash, second.hash);
        assert_eq!(second.prev_hash, first.hash);
    }
}
