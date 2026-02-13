use agave_geyser_plugin_interface::geyser_plugin_interface::{
    GeyserPlugin, GeyserPluginError, ReplicaAccountInfoVersions, Result,
};
use serde_json::Value;
use solana_sdk::bs58;
use solana_sdk::pubkey::Pubkey;
use solana_sdk::signature::Signature;
use solana_sdk::slot_history::Slot;
use std::array::TryFromSliceError;
use std::collections::HashMap;
use std::fmt::Debug;
use std::fs;
use std::sync::Mutex;
use thiserror::Error;

#[derive(Default, Debug, Eq, PartialEq, Hash)]
struct Address(String);

impl From<&[u8]> for Address {
    fn from(value: &[u8]) -> Self {
        Address(bs58::encode(value).into_string())
    }
}

type Accounts<T> = HashMap<Address, T>;

#[derive(Default, Debug)]
struct TokenProgram {
    token_accounts: Accounts<TokenAccount>,
    mint_accounts: Accounts<MintAccount>,
}

#[derive(Debug, Clone)]
enum DecodedAccount {
    Token(TokenAccount),
    Mint(MintAccount),
}

#[derive(Error, Debug)]
pub enum PluginError {
    #[error("failed to parse value: {0}")]
    ParseSlice(#[from] TryFromSliceError),
    #[error("invalid state")]
    InvalidState,
    #[error("unknown payload")]
    UnknownPayload,
}

#[allow(dead_code)]
#[derive(Debug)]
struct FieldDiff {
    field: &'static str,
    from: Value,
    to: Value,
}

trait Diff {
    fn diff(&self, new: &Self) -> Vec<FieldDiff>;
}

impl Diff for TokenAccount {
    fn diff(&self, new: &Self) -> Vec<FieldDiff> {
        let mut diffs = vec![];
        if self.amount != new.amount {
            diffs.push(FieldDiff {
                field: "amount",
                from: self.amount.into(),
                to: new.amount.into(),
            });
        }

        diffs
    }
}

impl Diff for MintAccount {
    fn diff(&self, new: &Self) -> Vec<FieldDiff> {
        let mut diffs = vec![];
        if self.supply != new.supply {
            diffs.push(FieldDiff {
                field: "supply",
                from: self.supply.into(),
                to: new.supply.into(),
            });
        }
        if self.mint_authority != new.mint_authority {
            diffs.push(FieldDiff {
                field: "mint_authority",
                from: self
                    .mint_authority
                    .map(|p| serde_json::Value::from(p.to_string()))
                    .unwrap_or(serde_json::Value::Null),
                to: self
                    .mint_authority
                    .map(|p| serde_json::Value::from(p.to_string()))
                    .unwrap_or(serde_json::Value::Null),
            });
        }
        if self.freeze_authority != new.freeze_authority {
            diffs.push(FieldDiff {
                field: "freeze_authority",
                from: self
                    .freeze_authority
                    .map(|p| serde_json::Value::from(p.to_string()))
                    .unwrap_or(serde_json::Value::Null),
                to: new
                    .freeze_authority
                    .map(|p| serde_json::Value::from(p.to_string()))
                    .unwrap_or(serde_json::Value::Null),
            });
        }
        diffs
    }
}

impl TryFrom<Vec<u8>> for DecodedAccount {
    type Error = PluginError;

    fn try_from(value: Vec<u8>) -> std::result::Result<Self, Self::Error> {
        match value.len() {
            TokenAccount::SIZE => Ok(DecodedAccount::Token(TokenAccount {
                mint: Pubkey::from(<[u8; 32]>::try_from(&value[0..32])?),
                owner: Pubkey::from(<[u8; 32]>::try_from(&value[32..64])?),
                amount: u64::from_le_bytes(value[64..72].try_into()?),
                delegate: unpack_coption_pubkey(&value[72..108]),
                state: match value[108] {
                    0 => AccountState::Uninitialized,
                    1 => AccountState::Initialized,
                    2 => AccountState::Frozen,
                    _ => return Err(PluginError::InvalidState),
                },
                is_native: unpack_coption_u64(&value[109..121]),
                delegated_amount: u64::from_le_bytes(value[121..129].try_into()?),
                close_authority: unpack_coption_pubkey(&value[129..165]),
            })),
            MintAccount::SIZE => Ok(DecodedAccount::Mint(MintAccount {
                mint_authority: unpack_coption_pubkey(&value[0..36]),
                supply: u64::from_le_bytes(value[36..44].try_into()?),
                decimals: value[44],
                is_initialized: value[45] != 0,
                freeze_authority: unpack_coption_pubkey(&value[46..82]),
            })),
            _ => Err(PluginError::UnknownPayload),
        }
    }
}

impl TokenProgram {
    fn insert(&mut self, address: Address, account: DecodedAccount) -> FieldDiffs {
        match account {
            DecodedAccount::Token(new) => self
                .token_accounts
                .insert(address, new.clone())
                .unwrap_or_default()
                .diff(&new),
            DecodedAccount::Mint(new) => self
                .mint_accounts
                .insert(address, new.clone())
                .unwrap_or_default()
                .diff(&new),
        }
    }
}

type FieldDiffs = Vec<FieldDiff>;

#[allow(dead_code)]
#[derive(Debug)]
pub struct Event<'a> {
    account: Pubkey,
    signature: Option<&'a Signature>,
    diffs: FieldDiffs,
    slot: Slot,
    program_id: Pubkey,
}

pub trait EventEmitter {
    fn emit(&self, event: Event);
}

#[derive(Default)]
struct LogEmitter;
impl EventEmitter for LogEmitter {
    fn emit(&self, event: Event) {
        println!("event: {:?}", event);
    }
}

#[derive(Default)]
pub struct StateDiffPlugin<E: EventEmitter> {
    emitter: E,
    token_program: Mutex<TokenProgram>,
    token_program_address: Pubkey,
}

impl<E: EventEmitter> Debug for StateDiffPlugin<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StateDiffPlugin").finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AccountState {
    Uninitialized,
    Initialized,
    Frozen,
}

impl Default for AccountState {
    fn default() -> Self {
        Self::Uninitialized
    }
}

// Token Account
#[derive(Debug, Clone, Default)]
pub struct TokenAccount {
    pub mint: Pubkey,                    // [0..32]
    pub owner: Pubkey,                   // [32..64]
    pub amount: u64,                     // [64..72]
    pub delegate: Option<Pubkey>,        // [72..76] tag + [76..108] pubkey
    pub state: AccountState,             // [108]
    pub is_native: Option<u64>,          // [109..113] tag + [113..121] value
    pub delegated_amount: u64,           // [121..129]
    pub close_authority: Option<Pubkey>, // [129..133] tag + [133..165] pubkey
}

impl TokenAccount {
    pub const SIZE: usize = 165;
}

// Mint Account
#[derive(Debug, Clone, Default)]
pub struct MintAccount {
    pub mint_authority: Option<Pubkey>, // [0..4] tag + [4..36] pubkey
    pub supply: u64,                    // [36..44]
    pub decimals: u8,                   // [44]
    pub is_initialized: bool,           // [45]
    pub freeze_authority: Option<Pubkey>, // [46..50] tag + 32 pubkey)
}

impl MintAccount {
    pub const SIZE: usize = 82;
}

// COption is Solana's on-chain Option — 4-byte LE tag (0 = None, 1 = Some)
fn unpack_coption_pubkey(data: &[u8]) -> Option<Pubkey> {
    let tag = u32::from_le_bytes(data[0..4].try_into().ok()?);
    match tag {
        0 => None,
        1 => Some(Pubkey::from(<[u8; 32]>::try_from(&data[4..36]).ok()?)),
        _ => None,
    }
}

fn unpack_coption_u64(data: &[u8]) -> Option<u64> {
    let tag = u32::from_le_bytes(data[0..4].try_into().ok()?);
    match tag {
        0 => None,
        1 => Some(u64::from_le_bytes(data[4..12].try_into().ok()?)),
        _ => None,
    }
}

impl<E: EventEmitter + Send + Sync + 'static> GeyserPlugin for StateDiffPlugin<E> {
    fn name(&self) -> &'static str {
        "state-diff-plugin"
    }

    fn on_load(&mut self, config_file: &str, _is_reload: bool) -> Result<()> {
        let config =
            fs::read_to_string(config_file).map_err(|e| GeyserPluginError::Custom(Box::new(e)))?;

        self.token_program_address = serde_json::from_str::<Value>(&config)
            .map_err(|e| GeyserPluginError::Custom(Box::new(e)))?
            .get("token_program")
            .ok_or_else(|| GeyserPluginError::Custom("token program key not present".into()))?
            .as_str()
            .ok_or_else(|| GeyserPluginError::Custom("failed to convert to string".into()))?
            .parse()
            .map_err(|e| GeyserPluginError::Custom(Box::new(e)))?;

        Ok(())
    }

    fn update_account(
        &self,
        account: ReplicaAccountInfoVersions,
        slot: Slot,
        is_startup: bool,
    ) -> Result<()> {
        if is_startup {
            return Ok(());
        }
        match account {
            ReplicaAccountInfoVersions::V0_0_3(info) => {
                if info.owner == self.token_program_address.as_ref() {
                    let diffs = self
                        .token_program
                        .lock()
                        .map_err(|_| GeyserPluginError::Custom("poisoned lock".into()))?
                        .insert(
                            info.pubkey.into(),
                            info.data
                                .to_vec()
                                .try_into()
                                .map_err(|e| GeyserPluginError::Custom(Box::new(e)))?,
                        );

                    self.emitter.emit(Event {
                        account: Pubkey::default(),
                        signature: info.txn.map(|txn| txn.signature()),
                        diffs,
                        slot,
                        program_id: self.token_program_address,
                    });
                }
            }
            _ => {
                println!("Not handled info version");
            }
        }

        Ok(())
    }
}

#[unsafe(no_mangle)]
#[allow(improper_ctypes_definitions)]
pub unsafe extern "C" fn _create_plugin() -> *mut dyn GeyserPlugin {
    Box::into_raw(Box::new(StateDiffPlugin::<LogEmitter>::default()))
}
