//! The accounts on other machines' connections (roamgate_accounts::machines
//! and ::machine): what the home gives a connection's machine and asks of
//! it, over a [`ProfileRpcHost`].

use std::path::Path;

use roamgate_accounts::AccountAgent;
use roamgate_accounts::machine::Reply;
use roamgate_accounts::machines::{Account, Applied, apply, kept_on, request};
use serde_json::Value;

use super::own_account::{OWN_AGENTS, own_profile};
use super::rpc::ProfileRpcHost;
use super::shared::{profile_account_id, profile_agent, profile_name};
use super::store::{
    AgentCommand, account_dir_of, data_root_for, profile_command_at, profiles_list, profiles_of,
};

/// The account of a profile, as the home holds it.
fn account_of(profile: &Value, home: &Path) -> Option<Account> {
    let (agent, dir) = account_dir_of(profile, home)?;
    Some(Account {
        agent,
        id: profile_account_id(profile)?.to_owned(),
        dir,
    })
}

/// One exchange with the connection's machine: the home's request, its
/// reply applied. The connection's id names its record.
async fn exchange(
    host: &dyn ProfileRpcHost,
    home: &Path,
    connection: &str,
    accounts: &[Account],
    own: &[(AccountAgent, Option<String>)],
    force: bool,
    now_ms: i64,
) -> Result<Applied, String> {
    let data_root = data_root_for(home);
    let mut asked = request(&data_root, connection, accounts, own, force);
    asked.now_ms = Some(now_ms);
    let asked = serde_json::to_value(&asked).map_err(|error| error.to_string())?;
    let answer = host.sync_accounts(asked).await?;
    let reply: Reply = serde_json::from_value(answer)
        .map_err(|_| "the machine's account work answered nothing readable".to_owned())?;
    Ok(apply(&data_root, connection, accounts, &reply, now_ms))
}

/// Gives an account profile's sign-in to the connection's machine, now
/// (prepared there, its current sign-in written): the command a session
/// starts with there. An account not signed in here, an agy account (its
/// sign-ins stay where they are), or a machine that cannot take it is an
/// error in words for the user.
pub async fn command_on_host(
    host: &dyn ProfileRpcHost,
    profile: &Value,
    home: &Path,
    now_ms: i64,
) -> Result<AgentCommand, String> {
    let name = profile_name(profile);
    let account = account_of(profile, home).ok_or("not an account profile")?;
    if account.agent == AccountAgent::Agy {
        return Err(format!(
            "{name} is an agy account: agy's sign-ins stay on the machine that holds them"
        ));
    }
    if roamgate_accounts::machines::given_auth_state(account.agent, &account.dir)
        != roamgate_accounts::AuthState::SignedIn
    {
        return Err(format!(
            "account {} is not ready: it is not signed in",
            account.id
        ));
    }
    let connection = host
        .connection()
        .ok_or("the connection of this session is not known")?;
    let accounts = [account.clone()];
    let applied = exchange(host, home, &connection, &accounts, &[], true, now_ms).await?;
    let key = format!("{}/{}", account.agent.id(), account.id);
    if let Some(error) = applied.errors.get(&key) {
        return Err(format!(
            "{name} could not be given to that machine: {error}"
        ));
    }
    let dir = applied
        .dirs
        .get(&key)
        .ok_or_else(|| format!("{name} could not be given to that machine"))?;
    for line in &applied.said {
        host.log(&format!("accounts: {line}"), Value::Null);
    }
    profile_command_at(profile, home, dir)
}

/// The home's upkeep of a connection's machine: the accounts given there
/// before and those the user's own sign-ins follow, kept the home's (a
/// newer sign-in an agent made there taken here first), and the user's
/// own sign-ins there following the same accounts as here. What it did,
/// for the log; the accounts whose newer sign-in was taken.
pub async fn keep_machine(
    host: &dyn ProfileRpcHost,
    settings: &Value,
    home: &Path,
    now_ms: i64,
) -> Result<Applied, String> {
    let connection = host.connection().ok_or("the connection is not known")?;
    let data_root = data_root_for(home);
    let list = profiles_list(&profiles_of(Some(settings)));
    let mut accounts: Vec<Account> = Vec::new();
    let mut add = |account: Account| {
        if !accounts
            .iter()
            .any(|known| known.agent == account.agent && known.id == account.id)
        {
            accounts.push(account);
        }
    };
    let mut own = Vec::new();
    for agent in OWN_AGENTS {
        let profile = own_profile(Some(settings), home, agent);
        if let Some(account) = profile
            .as_ref()
            .and_then(|profile| account_of(profile, home))
        {
            own.push((agent, Some(account.id.clone())));
            add(account);
        }
    }
    for (agent, id) in kept_on(&data_root, &connection) {
        if let Some(account) = list
            .iter()
            .filter(|profile| profile_agent(profile) == agent.id())
            .filter(|profile| profile_account_id(profile) == Some(id.as_str()))
            .find_map(|profile| account_of(profile, home))
        {
            add(account);
        }
    }
    if accounts.is_empty() {
        return Ok(Applied::default());
    }
    let mut applied = exchange(host, home, &connection, &accounts, &own, false, now_ms).await?;
    if applied.stale {
        let again = exchange(host, home, &connection, &accounts, &own, true, now_ms).await?;
        applied.said.extend(again.said);
        applied.adopted.extend(again.adopted);
        applied.errors = again.errors;
        applied.dirs = again.dirs;
    }
    Ok(applied)
}
