use clap::Command;
use serde::Serialize;

#[derive(Serialize)]
struct CliSchema {
    name: String,
    version: String,
    description: String,
    global_flags: Vec<ArgSchema>,
    commands: Vec<CommandSchema>,
}

#[derive(Serialize)]
struct CommandSchema {
    name: String,
    description: String,
    args: Vec<ArgSchema>,
}

#[derive(Serialize)]
struct ArgSchema {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    short: Option<String>,
    description: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    required: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    positional: bool,
    #[serde(rename = "type")]
    arg_type: String,
}

pub fn run(cmd: &Command) -> anyhow::Result<()> {
    let schema = build_schema(cmd);
    println!("{}", serde_json::to_string_pretty(&schema)?);
    Ok(())
}

fn build_schema(cmd: &Command) -> CliSchema {
    let global_flags: Vec<ArgSchema> = cmd
        .get_arguments()
        .filter(|a| a.get_id() != "help" && a.get_id() != "version")
        .map(|a| arg_to_schema(a, false))
        .collect();

    let commands: Vec<CommandSchema> = cmd
        .get_subcommands()
        .filter(|sub| !sub.is_hide_set())
        .map(|sub| {
            let args = sub
                .get_arguments()
                .filter(|a| a.get_id() != "help")
                .map(|a| arg_to_schema(a, sub.get_positionals().any(|p| p.get_id() == a.get_id())))
                .collect();
            CommandSchema {
                name: sub.get_name().to_string(),
                description: sub.get_about().map(|s| s.to_string()).unwrap_or_default(),
                args,
            }
        })
        .collect();

    CliSchema {
        name: cmd.get_name().to_string(),
        version: cmd.get_version().map(|s| s.to_string()).unwrap_or_default(),
        description: cmd.get_about().map(|s| s.to_string()).unwrap_or_default(),
        global_flags,
        commands,
    }
}

fn arg_to_schema(arg: &clap::Arg, is_positional: bool) -> ArgSchema {
    let short = arg.get_short().map(|c| c.to_string());
    let description = arg.get_help().map(|s| s.to_string()).unwrap_or_default();
    let required = arg.is_required_set();
    let arg_type = if arg.get_action().takes_values() {
        "string"
    } else {
        "bool"
    };

    ArgSchema {
        name: arg
            .get_long()
            .unwrap_or_else(|| arg.get_id().as_str())
            .to_string(),
        short,
        description,
        required,
        positional: is_positional,
        arg_type: arg_type.to_string(),
    }
}
