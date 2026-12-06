use std::io;

use brush_parser::{self, ast, word};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unsupported shell syntax")]
    Program(#[from] brush_parser::ParseError),
    #[error("unsupported shell word")]
    Word(#[from] brush_parser::WordParseError),
}

pub struct Invocation {
    pub arguments: Vec<Option<String>>,
    pub name: String,
}

pub fn invocations(source: &str) -> Result<Vec<Invocation>, Error> {
    let mut found = Vec::new();
    inspect(source, 0, &mut found)?;
    Ok(found)
}

fn options() -> brush_parser::ParserOptions {
    brush_parser::ParserOptions {
        enable_extended_globbing: true,
        posix_mode: false,
        sh_mode: false,
        tilde_expansion_at_word_start: true,
        tilde_expansion_after_colon: false,
        parser_impl: brush_parser::ParserImpl::Peg,
    }
}

fn inspect(source: &str, depth: usize, found: &mut Vec<Invocation>) -> Result<(), Error> {
    let reader = io::Cursor::new(source);
    let options = options();
    let mut parser = brush_parser::Parser::new(reader, &options);
    for list in &parser.parse_program()?.complete_commands {
        inspect_list(list, depth, found)?;
    }
    Ok(())
}

fn inspect_list(
    list: &ast::CompoundList,
    depth: usize,
    found: &mut Vec<Invocation>,
) -> Result<(), Error> {
    for item in &list.0 {
        let branches = item.0.additional.iter().map(|branch| match branch {
            ast::AndOr::And(pipeline) | ast::AndOr::Or(pipeline) => pipeline,
        });
        for command in std::iter::once(&item.0.first)
            .chain(branches)
            .flat_map(|pipeline| &pipeline.seq)
        {
            inspect_command(command, depth, found)?;
        }
    }
    Ok(())
}

fn inspect_command(
    command: &ast::Command,
    depth: usize,
    found: &mut Vec<Invocation>,
) -> Result<(), Error> {
    match command {
        ast::Command::Simple(simple) => inspect_simple(simple, depth, found),
        ast::Command::Compound(compound, _) => inspect_compound(compound, depth, found),
        ast::Command::Function(_) => Ok(()),
    }
}

fn inspect_compound(
    compound: &ast::CompoundCommand,
    depth: usize,
    found: &mut Vec<Invocation>,
) -> Result<(), Error> {
    match compound {
        ast::CompoundCommand::Subshell(group) => inspect_list(&group.list, depth, found)?,
        ast::CompoundCommand::BraceGroup(group) => inspect_list(&group.list, depth, found)?,
        ast::CompoundCommand::IfClause(branch) => {
            inspect_list(&branch.condition, depth, found)?;
            inspect_list(&branch.then, depth, found)?;
            for clause in branch.elses.iter().flatten() {
                if let Some(condition) = &clause.condition {
                    inspect_list(condition, depth, found)?;
                }
                inspect_list(&clause.body, depth, found)?;
            }
        }
        ast::CompoundCommand::ForClause(loop_command) => {
            for value in loop_command.values.iter().flatten() {
                inspect_word(value, depth, found)?;
            }
            inspect_list(&loop_command.body.list, depth, found)?;
        }
        ast::CompoundCommand::ArithmeticForClause(loop_command) => {
            inspect_list(&loop_command.body.list, depth, found)?;
        }
        ast::CompoundCommand::WhileClause(loop_command)
        | ast::CompoundCommand::UntilClause(loop_command) => {
            inspect_list(&loop_command.0, depth, found)?;
            inspect_list(&loop_command.1.list, depth, found)?;
        }
        ast::CompoundCommand::CaseClause(branch) => {
            inspect_word(&branch.value, depth, found)?;
            for case in &branch.cases {
                for pattern in &case.patterns {
                    inspect_word(pattern, depth, found)?;
                }
                if let Some(body) = &case.cmd {
                    inspect_list(body, depth, found)?;
                }
            }
        }
        ast::CompoundCommand::Coprocess(process) => inspect_command(&process.body, depth, found)?,
        ast::CompoundCommand::Arithmetic(_) | ast::CompoundCommand::ExtendedTest(_) => (),
    }
    Ok(())
}

fn inspect_simple(
    simple: &ast::SimpleCommand,
    depth: usize,
    found: &mut Vec<Invocation>,
) -> Result<(), Error> {
    for item in simple.prefix.iter().flat_map(|prefix| &prefix.0) {
        inspect_item(item, depth, found)?;
    }
    if let Some(executable) = &simple.word_or_name {
        inspect_word(executable, depth, found)?;
        let mut words = vec![literal(executable)?];
        for item in simple.suffix.iter().flat_map(|suffix| &suffix.0) {
            inspect_item(item, depth, found)?;
            match item {
                ast::CommandPrefixOrSuffixItem::Word(value)
                | ast::CommandPrefixOrSuffixItem::AssignmentWord(_, value) => {
                    let value = literal(value)?;
                    words.push(value);
                }
                ast::CommandPrefixOrSuffixItem::ProcessSubstitution(_, _) => words.push(None),
                ast::CommandPrefixOrSuffixItem::IoRedirect(_) => (),
            }
        }
        inspect_words(&words, depth, found)?;
    }
    Ok(())
}

fn inspect_item(
    item: &ast::CommandPrefixOrSuffixItem,
    depth: usize,
    found: &mut Vec<Invocation>,
) -> Result<(), Error> {
    match item {
        ast::CommandPrefixOrSuffixItem::Word(value) => inspect_word(value, depth, found)?,
        ast::CommandPrefixOrSuffixItem::AssignmentWord(assignment, _) => match &assignment.value {
            ast::AssignmentValue::Scalar(value) => inspect_word(value, depth, found)?,
            ast::AssignmentValue::Array(values) => {
                for (key, value) in values {
                    if let Some(key) = key {
                        inspect_word(key, depth, found)?;
                    }
                    inspect_word(value, depth, found)?;
                }
            }
        },
        ast::CommandPrefixOrSuffixItem::ProcessSubstitution(_, process) => {
            inspect_list(&process.list, depth, found)?;
        }
        ast::CommandPrefixOrSuffixItem::IoRedirect(_) => (),
    }
    Ok(())
}

fn inspect_word(value: &ast::Word, depth: usize, found: &mut Vec<Invocation>) -> Result<(), Error> {
    let options = options();
    let pieces = word::parse(&value.value, &options)?;
    inspect_pieces(&pieces, depth, found)
}

fn inspect_pieces(
    pieces: &[word::WordPieceWithSource],
    depth: usize,
    found: &mut Vec<Invocation>,
) -> Result<(), Error> {
    for piece in pieces {
        match &piece.piece {
            word::WordPiece::CommandSubstitution(source)
            | word::WordPiece::BackquotedCommandSubstitution(source)
                if depth < 8 =>
            {
                inspect(source, depth + 1, found)?;
            }
            word::WordPiece::DoubleQuotedSequence(nested)
            | word::WordPiece::GettextDoubleQuotedSequence(nested) => {
                inspect_pieces(nested, depth, found)?;
            }
            word::WordPiece::Text(_)
            | word::WordPiece::SingleQuotedText(_)
            | word::WordPiece::AnsiCQuotedText(_)
            | word::WordPiece::EscapeSequence(_)
            | word::WordPiece::TildeExpansion(_)
            | word::WordPiece::ParameterExpansion(_)
            | word::WordPiece::ArithmeticExpression(_)
            | word::WordPiece::CommandSubstitution(_)
            | word::WordPiece::BackquotedCommandSubstitution(_) => (),
        }
    }
    Ok(())
}

fn inspect_words(
    words: &[Option<String>],
    depth: usize,
    found: &mut Vec<Invocation>,
) -> Result<(), Error> {
    if let Some((Some(executable), arguments)) = words.split_first()
        && let Some(name) = executable
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
    {
        found.push(Invocation {
            name: name.to_string(),
            arguments: arguments.to_vec(),
        });
        if depth < 8 {
            inspect_launcher(name, arguments, depth + 1, found)?;
        }
    }
    Ok(())
}

fn inspect_launcher(
    name: &str,
    arguments: &[Option<String>],
    depth: usize,
    found: &mut Vec<Invocation>,
) -> Result<(), Error> {
    let mut args = arguments.iter();
    match name {
        "sandbox" | "exec" => inspect_words(arguments, depth, found)?,
        "command" => {
            let start = arguments
                .iter()
                .position(|arg| !matches!(arg.as_deref(), Some("-p" | "--")));
            inspect_operand(arguments, start, depth, found)?;
        }
        "env" => {
            let start = arguments
                .iter()
                .position(|arg| !matches!(arg.as_deref(), Some(value) if assignment(value)));
            inspect_operand(arguments, start, depth, found)?;
        }
        "bash" | "sh" | "dash" | "ksh" | "zsh" => {
            if matches!(args.next().and_then(Option::as_deref), Some("-c" | "-lc"))
                && let Some(Some(source)) = args.next()
            {
                inspect(source, depth, found)?;
            }
        }
        _ => (),
    }
    Ok(())
}

fn inspect_operand(
    arguments: &[Option<String>],
    start: Option<usize>,
    depth: usize,
    found: &mut Vec<Invocation>,
) -> Result<(), Error> {
    if let Some(remaining) = start.and_then(|index| arguments.get(index..))
        && matches!(remaining.first(), Some(Some(value)) if !value.starts_with('-'))
    {
        inspect_words(remaining, depth, found)?;
    }
    Ok(())
}

fn assignment(value: &str) -> bool {
    value.contains('=')
}

fn literal(value: &ast::Word) -> Result<Option<String>, Error> {
    let raw = &value.value;
    let parser_options = options();
    if word::parse_brace_expansions(raw, &parser_options)?.is_some_and(|parts| {
        parts
            .iter()
            .any(|part| matches!(part, word::BraceExpressionOrText::Expr(_)))
    }) {
        return Ok(None);
    }
    let pieces = word::parse(raw, &parser_options)?;
    let literal = literal_pieces(&pieces, false);
    Ok(literal)
}

fn literal_pieces(pieces: &[word::WordPieceWithSource], quoted: bool) -> Option<String> {
    let mut literal = String::new();
    for part in pieces {
        match &part.piece {
            word::WordPiece::Text(text) if quoted || !text.contains(['*', '?', '[']) => {
                let text = text.replace("\\\n", "");
                literal.push_str(&text);
            }
            word::WordPiece::SingleQuotedText(text) => literal.push_str(text),
            word::WordPiece::EscapeSequence(text) => {
                let escaped = text.strip_prefix('\\')?;
                if quoted && !escaped.starts_with(['$', '`', '"', '\\', '\n']) {
                    literal.push('\\');
                }
                let escaped = escaped.replace('\n', "");
                literal.push_str(&escaped);
            }
            word::WordPiece::DoubleQuotedSequence(parts) => {
                let nested = literal_pieces(parts, true)?;
                literal.push_str(&nested);
            }
            word::WordPiece::Text(_)
            | word::WordPiece::AnsiCQuotedText(_)
            | word::WordPiece::GettextDoubleQuotedSequence(_)
            | word::WordPiece::TildeExpansion(_)
            | word::WordPiece::ParameterExpansion(_)
            | word::WordPiece::CommandSubstitution(_)
            | word::WordPiece::BackquotedCommandSubstitution(_)
            | word::WordPiece::ArithmeticExpression(_) => return None,
        }
    }
    Some(literal)
}
