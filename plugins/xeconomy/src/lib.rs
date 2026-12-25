use velors_plugin_sdk::export_plugin;
use serde_json::{json, Map, Value};
use velors_plugin_sdk::*;

const STATE_KEY: &str = "economy_state";
const MAX_money: i64 = 9_000_000_000_000_000;
const MAX_TRANSACTIONS: usize = 100;
const DEFAULT_TOP_LIMIT: usize = 10;

#[derive(Default)]
struct XEconomyAPI;

impl XEconomyAPI {
    fn load_state(&self, ctx: &Context) -> Value {
        let state = ctx.kv_get(STATE_KEY);

        if state.get("moneys").and_then(Value::as_object).is_some()
            && state.get("transactions").and_then(Value::as_array).is_some()
        {
            state
        } else {
            json!({
                "moneys": {},
                "transactions": []
            })
        }
    }

    fn save_state(&self, ctx: &Context, state: Value) {
        ctx.kv_set(STATE_KEY, state);
    }

    fn normalize_name(name: &str) -> Result<String, String> {
        let name = name.trim();

        if name.is_empty() || name.len() > 16 {
            return Err("Invalid player name.".into());
        }

        if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err("Invalid player name.".into());
        }

        Ok(name.to_ascii_lowercase())
    }

    fn money(state: &Value, name: &str) -> i64 {
        state["moneys"][name]
            .as_i64()
            .filter(|v| *v >= 0 && *v <= MAX_money)
            .unwrap_or(0)
    }

    fn set_money(state: &mut Value, name: &str, amount: i64) {
        if !state["moneys"].is_object() {
            state["moneys"] = Value::Object(Map::new());
        }

        state["moneys"][name] = json!(amount);
    }

    fn record(state: &mut Value, entry: Value) {
        if !state["transactions"].is_array() {
            state["transactions"] = json!([]);
        }

        let entries = state["transactions"]
            .as_array_mut()
            .expect("transactions must be an array");

        entries.push(entry);

        if entries.len() > MAX_TRANSACTIONS {
            let excess = entries.len() - MAX_TRANSACTIONS;
            entries.drain(0..excess);
        }
    }

    fn parse_amount(raw: Option<&String>) -> Result<i64, String> {
        let amount = raw
            .ok_or_else(|| "Amount is required.".to_string())?
            .parse::<i64>()
            .map_err(|_| "Amount must be a whole number.".to_string())?;

        if amount <= 0 || amount > MAX_money {
            return Err(format!("Amount must be between 1 and {}.", MAX_money));
        }

        Ok(amount)
    }

    fn pay(
        &self,
        ctx: &Context,
        from: &str,
        to: &str,
        amount: i64,
    ) -> Result<(), String> {
        if amount <= 0 || amount > MAX_money {
            return Err("Invalid amount.".into());
        }

        let from = Self::normalize_name(from)?;
        let to = Self::normalize_name(to)?;

        if from == to {
            return Err("You cannot pay yourself.".into());
        }

        let mut state = self.load_state(ctx);

        let from_money = Self::money(&state, &from);
        let to_money = Self::money(&state, &to);

        if from_money < amount {
            return Err("Insufficient funds.".into());
        }

        let new_to = to_money
            .checked_add(amount)
            .filter(|v| *v <= MAX_money)
            .ok_or_else(|| "Target money limit exceeded.".to_string())?;

        Self::set_money(&mut state, &from, from_money - amount);
        Self::set_money(&mut state, &to, new_to);

        Self::record(&mut state, json!({
            "type": "pay",
            "from": from,
            "to": to,
            "amount": amount
        }));

        self.save_state(ctx, state);
        Ok(())
    }

    fn admin_change(
        &self,
        ctx: &Context,
        action: &str,
        target: &str,
        amount: i64,
    ) -> Result<i64, String> {
        if amount <= 0 || amount > MAX_money {
            return Err("Invalid amount.".into());
        }

        let target = Self::normalize_name(target)?;
        let mut state = self.load_state(ctx);
        let old = Self::money(&state, &target);

        let new = match action {
            "give" => old
                .checked_add(amount)
                .filter(|v| *v <= MAX_money)
                .ok_or_else(|| "money limit exceeded.".to_string())?,

            "take" => old
                .checked_sub(amount)
                .filter(|v| *v >= 0)
                .ok_or_else(|| "Player does not have enough money.".to_string())?,

            "set" => amount,

            _ => return Err("Unknown economy action.".into()),
        };

        Self::set_money(&mut state, &target, new);

        Self::record(&mut state, json!({
            "type": action,
            "player": target,
            "old_money": old,
            "new_money": new,
            "amount": amount
        }));

        self.save_state(ctx, state);
        Ok(new)
    }

    fn top(&self, ctx: &Context) -> String {
        let state = self.load_state(ctx);

        let mut entries: Vec<(String, i64)> = state["moneys"]
            .as_object()
            .map(|moneys| {
                moneys.iter()
                    .filter_map(|(name, value)| {
                        value.as_i64()
                            .filter(|v| *v >= 0)
                            .map(|amount| (name.clone(), amount))
                    })
                    .collect()
            })
            .unwrap_or_default();

        entries.sort_by(|a, b| {
            b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0))
        });

        if entries.is_empty() {
            return "No economy data yet.".into();
        }

        let lines = entries
            .iter()
            .take(DEFAULT_TOP_LIMIT)
            .enumerate()
            .map(|(i, (name, amount))| {
                format!("{}. {}: ${}", i + 1, name, amount)
            })
            .collect::<Vec<_>>()
            .join(" | ");

        format!("money Top: {}", lines)
    }

    fn service_result(
        &self,
        ctx: &Context,
        method: &str,
        payload: Value,
    ) -> Value {
        match method {
            "money" | "get_money" => {
                let Some(name) = payload
                    .get("player")
                    .or_else(|| payload.get("name"))
                    .and_then(Value::as_str)
                else {
                    return json!({
                        "ok": false,
                        "error": "player is required"
                    });
                };

                match Self::normalize_name(name) {
                    Ok(name) => {
                        let state = self.load_state(ctx);

                        json!({
                            "ok": true,
                            "player": name,
                            "money": Self::money(&state, &name)
                        })
                    }
                    Err(error) => json!({
                        "ok": false,
                        "error": error
                    }),
                }
            }

            "deposit" | "withdraw" => {
                let Some(name) = payload
                    .get("player")
                    .and_then(Value::as_str)
                else {
                    return json!({
                        "ok": false,
                        "error": "player is required"
                    });
                };

                let Some(amount) = payload
                    .get("amount")
                    .and_then(Value::as_i64)
                else {
                    return json!({
                        "ok": false,
                        "error": "integer amount is required"
                    });
                };

                let action = if method == "deposit" {
                    "give"
                } else {
                    "take"
                };

                match self.admin_change(ctx, action, name, amount) {
                    Ok(money) => json!({
                        "ok": true,
                        "money": money
                    }),
                    Err(error) => json!({
                        "ok": false,
                        "error": error
                    }),
                }
            }

            "transfer" | "pay" => {
                let (
                    Some(from),
                    Some(to),
                    Some(amount)
                ) = (
                    payload.get("from").and_then(Value::as_str),
                    payload.get("to").and_then(Value::as_str),
                    payload.get("amount").and_then(Value::as_i64),
                ) else {
                    return json!({
                        "ok": false,
                        "error": "from, to and integer amount are required"
                    });
                };

                match self.pay(ctx, from, to, amount) {
                    Ok(()) => json!({"ok": true}),
                    Err(error) => json!({
                        "ok": false,
                        "error": error
                    }),
                }
            }

            _ => json!({
                "ok": false,
                "error": "unknown method"
            }),
        }
    }
}

impl Plugin for XEconomyAPI {
    const COMMANDS: &'static [CommandSpec] = &[
        CommandSpec::new("mymoney", "Show your money"),

        CommandSpec::new("topmoney", "Show the richest players"),

        CommandSpec::new("pay", "Send money to another player")
            .params(&["player:player", "amount:int"]),

        CommandSpec::new("takemoney", "Take money from a player")
            .permission("xeconomy.admin")
            .params(&["player:player", "amount:int"]),

        CommandSpec::new("givemoney", "Give money to a player")
            .permission("xeconomy.admin")
            .params(&["player:player", "amount:int"]),

        CommandSpec::new("setmoney", "Set a player's money")
            .permission("xeconomy.admin")
            .params(&["player:player", "amount:int"]),
    ];

    fn on_enable(&mut self, ctx: &mut Context) {
        ctx.info("XEconomyAPI enabled.");
        ctx.register_service("economy", "0.1.0", 100);
        ctx.info("Economy service registered as 'economy'");
    }

    fn on_command(
        &mut self,
        ctx: &mut Context,
        cmd: &CommandContext,
    ) -> Result<String, String> {
        match cmd.name.as_str() {
            "mymoney" => {
                if cmd.sender.name == "CONSOLE" {
                    return Err("This command can only be used in-game.".into());
                }

                let player = Self::normalize_name(&cmd.sender.name)?;
                let state = self.load_state(ctx);

                Ok(format!(
                    "Your money: ${}",
                    Self::money(&state, &player)
                ))
            }

            "topmoney" => Ok(self.top(ctx)),

            "pay" => {
                if cmd.sender.name == "CONSOLE" {
                    return Err("This command can only be used in-game.".into());
                }

                let target = cmd.args
                    .get(0)
                    .ok_or("Usage: /pay <player> <amount>")?;

                let amount = Self::parse_amount(cmd.args.get(1))?;

                self.pay(
                    ctx,
                    &cmd.sender.name,
                    target,
                    amount
                )?;

                Ok(format!(
                    "Payment sent: ${} to {}.",
                    amount,
                    target
                ))
            }

            "takemoney" | "givemoney" | "setmoney" => {
                let target = cmd.args
                    .get(0)
                    .ok_or("Usage: /<command> <player> <amount>")?;

                let amount = Self::parse_amount(cmd.args.get(1))?;

                let action = match cmd.name.as_str() {
                    "takemoney" => "take",
                    "givemoney" => "give",
                    "setmoney" => "set",
                    _ => unreachable!(),
                };

                let money = self.admin_change(
                    ctx,
                    action,
                    target,
                    amount
                )?;

                Ok(format!(
                    "{}'s money is now ${}.",
                    target,
                    money
                ))
            }

            _ => Err("Unknown XEconomyAPI command.".into()),
        }
    }

    fn on_service(
        &mut self,
        ctx: &mut Context,
        method: &str,
        payload: Value,
    ) -> Value {
        self.service_result(ctx, method, payload)
    }
}

export_plugin!(XEconomyAPI);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_normalized() {
        assert_eq!(
            XEconomyAPI::normalize_name("Haedar_XD").unwrap(),
            "haedar_xd"
        );

        assert!(XEconomyAPI::normalize_name("bad name").is_err());
    }

    #[test]
    fn invalid_amounts_are_rejected() {
        assert!(XEconomyAPI::parse_amount(None).is_err());
        assert!(XEconomyAPI::parse_amount(Some(&"0".to_string())).is_err());
        assert!(XEconomyAPI::parse_amount(Some(&"-5".to_string())).is_err());

        assert_eq!(
            XEconomyAPI::parse_amount(Some(&"25".to_string())).unwrap(),
            25
        );
    }
}