#![no_std]
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, token, Address, Env, String, Vec,
};

/// OrbitSplit — a Stellar payment splitter.
///
/// Anyone can create a named split (a list of recipient addresses with
/// integer shares). Anyone can fund a split with XLM (the native asset).
/// Anyone can trigger `distribute`, which pays every recipient their share
/// of the split's current balance, pro-rata. Dust (integer-division
/// remainder, in stroops) stays in the split for the next distribution.
#[contract]
pub struct OrbitSplit;

#[cfg(test)]
mod test;

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Split {
    pub creator: Address,
    pub recipients: Vec<Address>,
    pub shares: Vec<u32>,
    pub total_shares: u32,
    /// Current undistributed balance, in stroops (1 XLM = 10_000_000).
    pub balance: i128,
    pub total_received: i128,
    pub total_distributed: i128,
}

#[contracttype]
pub enum DataKey {
    /// The Stellar Asset Contract address of the token this splitter uses
    /// (native XLM on the network it is deployed to). Set once by `init`.
    Token,
    Split(String),
    /// All split ids, in creation order.
    Splits,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    SplitAlreadyExists = 3,
    SplitNotFound = 4,
    InvalidInput = 5,
    EmptyBalance = 6,
}

const MAX_RECIPIENTS: u32 = 20;
const MAX_ID_LEN: u32 = 64;

fn read_token(env: &Env) -> Result<Address, Error> {
    env.storage()
        .instance()
        .get(&DataKey::Token)
        .ok_or(Error::NotInitialized)
}

fn read_split(env: &Env, id: &String) -> Result<Split, Error> {
    env.storage()
        .persistent()
        .get(&DataKey::Split(id.clone()))
        .ok_or(Error::SplitNotFound)
}

fn write_split(env: &Env, id: &String, split: &Split) {
    env.storage().persistent().set(&DataKey::Split(id.clone()), split);
}

#[contractimpl]
impl OrbitSplit {
    /// One-time setup: bind this splitter to a token contract (the native
    /// XLM Stellar Asset Contract on the deployment network).
    pub fn init(env: Env, token: Address) -> Result<(), Error> {
        if env.storage().instance().has(&DataKey::Token) {
            return Err(Error::AlreadyInitialized);
        }
        env.storage().instance().set(&DataKey::Token, &token);
        env.storage()
            .instance()
            .set(&DataKey::Splits, &Vec::<String>::new(&env));
        Ok(())
    }

    /// The token this splitter accepts.
    pub fn token(env: Env) -> Result<Address, Error> {
        read_token(&env)
    }

    /// Create a split. `creator` must sign. `recipients` and `shares`
    /// must be the same length, 1..=20 entries, every share > 0, and no
    /// recipient may appear twice. `id` must be 1..=64 chars and unused.
    pub fn create_split(
        env: Env,
        creator: Address,
        id: String,
        recipients: Vec<Address>,
        shares: Vec<u32>,
    ) -> Result<(), Error> {
        creator.require_auth();
        read_token(&env)?; // must be initialized

        let id_len = id.len();
        if id_len == 0 || id_len > MAX_ID_LEN {
            return Err(Error::InvalidInput);
        }
        let n = recipients.len();
        if n == 0 || n > MAX_RECIPIENTS || n != shares.len() {
            return Err(Error::InvalidInput);
        }
        if env.storage().persistent().has(&DataKey::Split(id.clone())) {
            return Err(Error::SplitAlreadyExists);
        }

        let mut total_shares: u32 = 0;
        for i in 0..n {
            let share = shares.get(i).unwrap();
            if share == 0 {
                return Err(Error::InvalidInput);
            }
            total_shares = total_shares.checked_add(share).ok_or(Error::InvalidInput)?;
            // No duplicate recipients.
            for j in 0..i {
                if recipients.get(j).unwrap() == recipients.get(i).unwrap() {
                    return Err(Error::InvalidInput);
                }
            }
        }

        let split = Split {
            creator,
            recipients,
            shares,
            total_shares,
            balance: 0,
            total_received: 0,
            total_distributed: 0,
        };
        write_split(&env, &id, &split);

        let mut ids: Vec<String> = env
            .storage()
            .instance()
            .get(&DataKey::Splits)
            .unwrap_or(Vec::new(&env));
        ids.push_back(id);
        env.storage().instance().set(&DataKey::Splits, &ids);
        Ok(())
    }

    /// Fund a split with `amount` stroops of the bound token, pulled from
    /// `from` (who must sign). The contract holds the funds until
    /// `distribute` is called.
    pub fn deposit(env: Env, id: String, from: Address, amount: i128) -> Result<i128, Error> {
        from.require_auth();
        if amount <= 0 {
            return Err(Error::InvalidInput);
        }
        let token_addr = read_token(&env)?;
        let mut split = read_split(&env, &id)?;

        let client = token::Client::new(&env, &token_addr);
        client.transfer(&from, &env.current_contract_address(), &amount);

        split.balance += amount;
        split.total_received += amount;
        write_split(&env, &id, &split);
        Ok(split.balance)
    }

    /// Pay every recipient their pro-rata share of the split's current
    /// balance. Anyone may call this. Returns the amount paid to each
    /// recipient, in the same order as the split's recipient list.
    /// Integer-division remainder (dust) stays in the split.
    pub fn distribute(env: Env, id: String) -> Result<Vec<i128>, Error> {
        let token_addr = read_token(&env)?;
        let mut split = read_split(&env, &id)?;
        if split.balance <= 0 {
            return Err(Error::EmptyBalance);
        }

        let balance = split.balance;
        let total = split.total_shares as i128;
        let client = token::Client::new(&env, &token_addr);
        let contract = env.current_contract_address();

        let mut paid = Vec::new(&env);
        let mut paid_total: i128 = 0;
        for i in 0..split.recipients.len() {
            let amount = balance * split.shares.get(i).unwrap() as i128 / total;
            if amount > 0 {
                client.transfer(&contract, &split.recipients.get(i).unwrap(), &amount);
                paid_total += amount;
            }
            paid.push_back(amount);
        }

        split.balance -= paid_total;
        split.total_distributed += paid_total;
        write_split(&env, &id, &split);
        Ok(paid)
    }

    /// Read a split's current state.
    pub fn get_split(env: Env, id: String) -> Result<Split, Error> {
        read_split(&env, &id)
    }

    /// All split ids, in creation order.
    pub fn list_splits(env: Env) -> Vec<String> {
        env.storage()
            .instance()
            .get(&DataKey::Splits)
            .unwrap_or(Vec::new(&env))
    }
}
