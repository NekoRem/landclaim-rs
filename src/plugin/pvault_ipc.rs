use pumpkin_plugin_api::ipc;
use pumpkin_plugin_api::uuid::Uuid;
use pvault_proto::{
    AccountId, Deposit, GetCurrency, Message, Request, Response, SPEC_VERSION, Withdraw, request,
    response,
};

use crate::pvault::{self, Currency, Reply};

use super::state::{state, state_read};

pub fn account_of(id: &Uuid) -> AccountId {
    AccountId::player(pvault::uuid_bytes(id.high, id.low))
}

async fn round_trip(body: request::Body) -> Result<response::Body, Reply> {
    let bytes = Request::new(body).encode_to_vec();
    let reply = match ipc::send_ipc_message(pvault_proto::PLUGIN_NAME.to_string(), bytes).await {
        Ok(Ok(reply)) => reply,
        Ok(Err(s)) => {
            tracing::error!("PVault rejected our request: {s}");
            return Err(Reply::Rejected);
        }
        Err(()) => return Err(Reply::Unreachable),
    };
    let response = match Response::decode(reply.as_slice()) {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("PVault response undecodable: {e}");
            return Err(Reply::Rejected);
        }
    };
    if let Some(v) = response.version
        && !SPEC_VERSION.is_compatible_with(&v)
    {
        return Err(Reply::Error {
            code: pvault::ERR_VERSION_MISMATCH,
            message: format!("PVault speaks {v}"),
            balance: 0,
        });
    }
    response.body.ok_or(Reply::Rejected)
}

async fn balance_op(body: request::Body) -> Reply {
    match round_trip(body).await {
        Ok(response::Body::Balance(b)) => Reply::Balance { amount: b.amount },
        Ok(response::Body::Error(e)) => Reply::Error {
            code: e.code,
            message: e.message,
            balance: e.balance,
        },
        Ok(_) => Reply::Rejected,
        Err(reply) => reply,
    }
}

pub async fn withdraw(account: AccountId, cost: i64, reason: String) -> Reply {
    balance_op(request::Body::Withdraw(Withdraw {
        account: Some(account),
        amount: cost,
        reason,
    }))
    .await
}

pub async fn deposit(account: AccountId, proceeds: i64, reason: String) -> Reply {
    balance_op(request::Body::Deposit(Deposit {
        account: Some(account),
        amount: proceeds,
        reason,
    }))
    .await
}

pub async fn currency() -> Option<Currency> {
    if let Some(c) = state_read().currency.clone() {
        return Some(c);
    }
    let fetched = match round_trip(request::Body::GetCurrency(GetCurrency {})).await {
        Ok(response::Body::Currency(c)) => Currency {
            name: c.name,
            plural: c.plural,
            symbol: c.symbol,
            fraction_digits: c.fraction_digits,
        },
        _ => return None,
    };
    state().currency = Some(fetched.clone());
    Some(fetched)
}
