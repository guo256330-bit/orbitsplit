#![cfg(test)]

use crate::{OrbitSplit, OrbitSplitClient};
use soroban_sdk::{
    testutils::Address as _,
    token::{StellarAssetClient, TokenClient},
    vec, Address, Env, String,
};

const XLM: i128 = 10_000_000; // stroops per XLM

struct Fixture {
    env: Env,
    client: OrbitSplitClient<'static>,
    token: Address,
    alice: Address,
    bob: Address,
    carol: Address,
}

fn setup() -> Fixture {
    let env = Env::default();
    env.mock_all_auths();
    let contract_id = env.register(OrbitSplit, ());
    let client = OrbitSplitClient::new(&env, &contract_id);
    let admin = Address::generate(&env);
    let token = env.register_stellar_asset_contract_v2(admin).address();
    let sac = StellarAssetClient::new(&env, &token);
    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let carol = Address::generate(&env);
    sac.mint(&alice, &(1_000 * XLM));
    sac.mint(&bob, &(100 * XLM));
    client.init(&token);
    Fixture {
        env,
        client,
        token,
        alice,
        bob,
        carol,
    }
}

fn id(env: &Env, s: &str) -> String {
    String::from_str(env, s)
}

#[test]
fn happy_path_equal_split() {
    let f = setup();
    let token_client = TokenClient::new(&f.env, &f.token);

    f.client.create_split(
        &f.alice,
        &id(&f.env, "team"),
        &vec![&f.env, f.bob.clone(), f.carol.clone()],
        &vec![&f.env, 1, 1],
    );

    let balance = f
        .client
        .deposit(&id(&f.env, "team"), &f.alice, &(100 * XLM));
    assert_eq!(balance, 100 * XLM);

    let paid = f.client.distribute(&id(&f.env, "team"));
    assert_eq!(paid, vec![&f.env, 50 * XLM, 50 * XLM]);
    assert_eq!(token_client.balance(&f.bob), 150 * XLM); // 100 minted + 50 paid
    assert_eq!(token_client.balance(&f.carol), 50 * XLM);
    assert_eq!(token_client.balance(&f.client.address), 0);

    let split = f.client.get_split(&id(&f.env, "team"));
    assert_eq!(split.balance, 0);
    assert_eq!(split.total_received, 100 * XLM);
    assert_eq!(split.total_distributed, 100 * XLM);
    assert_eq!(split.total_shares, 2);
}

#[test]
fn uneven_shares_leave_dust() {
    let f = setup();
    f.client.create_split(
        &f.alice,
        &id(&f.env, "uneven"),
        &vec![&f.env, f.bob.clone(), f.carol.clone()],
        &vec![&f.env, 1, 2],
    );
    f.client
        .deposit(&id(&f.env, "uneven"), &f.alice, &(10 * XLM));
    let paid = f.client.distribute(&id(&f.env, "uneven"));
    // 10 XLM split 1:2 -> 3.3333333 and 6.6666666 XLM, 1 stroop of dust stays.
    assert_eq!(paid, vec![&f.env, 33_333_333, 66_666_666]);
    let split = f.client.get_split(&id(&f.env, "uneven"));
    assert_eq!(split.balance, 1);
    assert_eq!(split.total_distributed, 10 * XLM - 1);
}

#[test]
fn multiple_deposits_accumulate() {
    let f = setup();
    f.client.create_split(
        &f.alice,
        &id(&f.env, "pot"),
        &vec![&f.env, f.bob.clone()],
        &vec![&f.env, 1],
    );
    f.client.deposit(&id(&f.env, "pot"), &f.alice, &(10 * XLM));
    f.client.deposit(&id(&f.env, "pot"), &f.bob, &(5 * XLM));
    let paid = f.client.distribute(&id(&f.env, "pot"));
    assert_eq!(paid, vec![&f.env, 15 * XLM]);
}

#[test]
fn create_split_validation() {
    let f = setup();
    // Mismatched lengths.
    assert!(f
        .client
        .try_create_split(
            &f.alice,
            &id(&f.env, "a"),
            &vec![&f.env, f.bob.clone()],
            &vec![&f.env, 1, 1],
        )
        .is_err());
    // Zero share.
    assert!(f
        .client
        .try_create_split(
            &f.alice,
            &id(&f.env, "b"),
            &vec![&f.env, f.bob.clone()],
            &vec![&f.env, 0],
        )
        .is_err());
    // Duplicate recipient.
    assert!(f
        .client
        .try_create_split(
            &f.alice,
            &id(&f.env, "c"),
            &vec![&f.env, f.bob.clone(), f.bob.clone()],
            &vec![&f.env, 1, 1],
        )
        .is_err());
    // Empty recipients.
    assert!(f
        .client
        .try_create_split(
            &f.alice,
            &id(&f.env, "d"),
            &vec![&f.env],
            &vec![&f.env],
        )
        .is_err());
    // Empty id.
    assert!(f
        .client
        .try_create_split(
            &f.alice,
            &id(&f.env, ""),
            &vec![&f.env, f.bob.clone()],
            &vec![&f.env, 1],
        )
        .is_err());
    // Duplicate id.
    f.client.create_split(
        &f.alice,
        &id(&f.env, "dup"),
        &vec![&f.env, f.bob.clone()],
        &vec![&f.env, 1],
    );
    assert!(f
        .client
        .try_create_split(
            &f.alice,
            &id(&f.env, "dup"),
            &vec![&f.env, f.carol.clone()],
            &vec![&f.env, 1],
        )
        .is_err());
}

#[test]
fn deposit_validation() {
    let f = setup();
    f.client.create_split(
        &f.alice,
        &id(&f.env, "pot"),
        &vec![&f.env, f.bob.clone()],
        &vec![&f.env, 1],
    );
    // Zero amount.
    assert!(f
        .client
        .try_deposit(&id(&f.env, "pot"), &f.alice, &0)
        .is_err());
    // Unknown split.
    assert!(f
        .client
        .try_deposit(&id(&f.env, "nope"), &f.alice, &(1 * XLM))
        .is_err());
    // Unknown split for distribute / get.
    assert!(f.client.try_distribute(&id(&f.env, "nope")).is_err());
    assert!(f.client.try_get_split(&id(&f.env, "nope")).is_err());
}

#[test]
fn distribute_empty_fails() {
    let f = setup();
    f.client.create_split(
        &f.alice,
        &id(&f.env, "empty"),
        &vec![&f.env, f.bob.clone()],
        &vec![&f.env, 1],
    );
    assert!(f.client.try_distribute(&id(&f.env, "empty")).is_err());
}

#[test]
fn init_twice_fails_and_views_work() {
    let f = setup();
    assert!(f.client.try_init(&f.token).is_err());
    assert_eq!(f.client.token(), f.token);
    assert_eq!(f.client.list_splits(), vec![&f.env]);

    f.client.create_split(
        &f.alice,
        &id(&f.env, "one"),
        &vec![&f.env, f.bob.clone()],
        &vec![&f.env, 1],
    );
    f.client.create_split(
        &f.alice,
        &id(&f.env, "two"),
        &vec![&f.env, f.carol.clone()],
        &vec![&f.env, 3],
    );
    assert_eq!(
        f.client.list_splits(),
        vec![&f.env, id(&f.env, "one"), id(&f.env, "two")]
    );
    let split = f.client.get_split(&id(&f.env, "two"));
    assert_eq!(split.creator, f.alice);
    assert_eq!(split.total_shares, 3);
}
