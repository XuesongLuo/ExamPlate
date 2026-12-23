//! Test data only. No source, paths, RPC method names or script evaluation.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    name: String,
    steps: Vec<Step>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    op: String,
    method: String,
    #[serde(default)]
    args: Vec<Value>,
    equals: Option<Value>,
}

fn number(v: &Value) -> bool {
    v.as_u64().is_some_and(|n| n <= 9_007_199_254_740_991)
        || v.as_str().is_some_and(|s| {
            !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
                && (s == "0" || !s.starts_with('0'))
                && (s.len(),s) <= (78,"115792089237316195423570985008687907853269984665640564039457584007913129639935")
        })
}

pub(crate) fn validate(input: &str) -> Result<()> {
    let plan: Plan = serde_json::from_str(input).context("合约测试 JSON 格式错误")?;
    ensure!(
        !plan.name.trim().is_empty()
            && plan.name.len() <= 90
            && !plan.name.contains(char::is_control),
        "测试名称为空或过长"
    );
    ensure!(
        (1..=14).contains(&plan.steps.len()),
        "每个测试需要 1 至 14 步"
    );
    let mut sent = false;
    let mut asserted = false;
    for step in plan.steps {
        let (name, params) = step
            .method
            .strip_suffix(')')
            .and_then(|s| s.split_once('('))
            .context("缺少完整方法签名")?;
        ensure!(
            !name.is_empty()
                && name.len() <= 64
                && !name.starts_with(|c: char| c.is_ascii_digit())
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "方法名无效"
        );
        let types: Vec<_> = if params.is_empty() {
            vec![]
        } else {
            params.split(',').collect()
        };
        ensure!(
            types.len() <= 8
                && types.len() == step.args.len()
                && types.iter().zip(&step.args).all(|(ty, v)| match *ty {
                    "uint256" => number(v),
                    "address" => v == "$sender",
                    _ => false,
                }),
            "请按签名使用 uint256 整数或 $sender 地址"
        );
        ensure!(
            if step.op == "read" {
                step.equals.as_ref().is_some_and(number)
            } else {
                step.equals.is_none()
            },
            "只有 read 需要 equals 整数"
        );
        match step.op.as_str() {
            "send" => {}
            "read" | "revert" => asserted = true,
            "event" if sent => asserted = true,
            _ => anyhow::bail!("步骤无效，event 必须紧跟 send"),
        }
        sent = step.op == "send";
    }
    ensure!(asserted, "每个测试至少需要一个断言");
    Ok(())
}

#[test]
fn plans_require_assertions_and_typed_arguments() {
    for case in serde_json::from_str::<Value>(include_str!("../../judge/contract/Box.tests.json"))
        .unwrap()["tests"]
        .as_array()
        .unwrap()
    {
        validate(&json!({"name":case["name"],"steps":case["steps"]}).to_string()).unwrap();
    }
    for step in [
        json!({"op":"send","method":"set(uint256)","args":[1]}),
        json!({"op":"read","method":"value()","equals":-1}),
        json!({"op":"read","method":"value()","equals":0,"script":"invalid"}),
        json!({"op":"event","method":"Updated()"}),
        json!({"op":"revert","method":"set(uint256)","args":[9007199254740992u64]}),
    ] {
        assert!(validate(&json!({"name":"test","steps":[step]}).to_string()).is_err());
    }
}
