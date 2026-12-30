use std::collections::HashSet;

use commons_pg::sql_transaction::iso_to_naivedate;
use dkdto::web_types::TagType;

use crate::engine::generator::TagDefinition;
use crate::filter::filter_ast::{ComparisonOperator, FilterCondition, FilterExpressionAST, FilterValue, ResolvedElement};
use crate::filter::filter_lexer::{pattern_to_text, PatternPart};

/// F0005 — bundle of a typed (resolved) filter AST and the tag definitions
/// it was resolved against. Carrying `definitions` makes the SQL stage's
/// precondition visible in the type system: untyped ASTs cannot reach SQL
/// generation without going through the resolver.
pub(crate) struct ResolvedFilter {
    pub ast: FilterExpressionAST,
    pub definitions: Vec<TagDefinition>,
}

/// F0005 — errors produced by the type resolver stage.
#[derive(Debug)]
pub(crate) enum FilterResolutionError {
    InvalidDateLiteral { tag: String, value: String },
    IncompatibleValueShape { tag: String, tag_type: TagType, got: &'static str },
    /// F0007 — the operator `IS` compares exact sets
    WildcardNotAllowed { tag: String, value: String },
    /// F0007 — a list element without wildcard must be in the vocabulary of the tag
    UnknownPredefValue { tag: String, value: String },
}

/// Walk an AST and collect every attribute name referenced by any
/// `Condition` leaf — needed to know which `TagDefinition`s to load
/// before SQL emission.
pub(crate) fn collect_attribute_names(ast: &FilterExpressionAST) -> HashSet<String> {
    let mut out = HashSet::new();
    walk(ast, &mut out);
    out
}

fn walk(ast: &FilterExpressionAST, out: &mut HashSet<String>) {
    match ast {
        FilterExpressionAST::Condition(fc) => {
            out.insert(fc.attribute.clone());
        }
        FilterExpressionAST::Logical { leaves, .. } => {
            for l in leaves {
                walk(l, out);
            }
        }
    }
}

/// Rewrite every `Condition` whose attribute resolves to `TagType::Date`:
/// parse its `ValueString` via `iso_to_naivedate` and replace it with a
/// `FilterValue::ValueDate(NaiveDate)`. The `ValueList` of a `TagType::Multi`
/// becomes a `ValueSet`. Other variants pass through.
pub(crate) fn resolve_filter_value_types(
    ast: FilterExpressionAST,
    definitions: Vec<TagDefinition>,
) -> Result<ResolvedFilter, FilterResolutionError> {
    let rewritten = rewrite(ast, &definitions)?;
    Ok(ResolvedFilter { ast: rewritten, definitions })
}

fn rewrite(
    ast: FilterExpressionAST,
    definitions: &[TagDefinition],
) -> Result<FilterExpressionAST, FilterResolutionError> {
    match ast {
        FilterExpressionAST::Condition(fc) => {
            let rewritten = rewrite_condition(fc, definitions)?;
            Ok(FilterExpressionAST::Condition(rewritten))
        }
        FilterExpressionAST::Logical { operator, leaves } => {
            let mut new_leaves = Vec::with_capacity(leaves.len());
            for leaf in leaves {
                let r = rewrite(*leaf, definitions)?;
                new_leaves.push(Box::new(r));
            }
            Ok(FilterExpressionAST::Logical { operator, leaves: new_leaves })
        }
    }
}

fn rewrite_condition(
    fc: FilterCondition,
    definitions: &[TagDefinition],
) -> Result<FilterCondition, FilterResolutionError> {
    let definition = definitions.iter().find(|d| d.tag_names == fc.attribute);

    let Some(def) = definition else {
        // The tag is unknown here — let the downstream "verify-tags-exist"
        // stage produce the canonical TagUnknown error. Pass through unchanged.
        return Ok(fc);
    };

    if def.tag_type == TagType::Multi {
        return resolve_list(fc, def.predef_values.as_deref().unwrap_or_default());
    }

    if def.tag_type != TagType::Date {
        return Ok(fc);
    }

    match &fc.value {
        FilterValue::ValueString(s) => {
            let parsed = iso_to_naivedate(s).map_err(|_| FilterResolutionError::InvalidDateLiteral {
                tag: fc.attribute.clone(),
                value: s.clone(),
            })?;
            Ok(FilterCondition { value: FilterValue::ValueDate(parsed), ..fc })
        }
        other => {
            let got = filter_value_kind(other);
            Err(FilterResolutionError::IncompatibleValueShape {
                tag: fc.attribute.clone(),
                tag_type: def.tag_type,
                got,
            })
        }
    }
}

/// F0007 — replace the list of a multi tag by the values of the vocabulary that each element stands for.
/// A value that is not a list passes through: `verify_filter_conditions` reports the wrong operator.
fn resolve_list(fc: FilterCondition, vocabulary: &[String]) -> Result<FilterCondition, FilterResolutionError> {
    let FilterValue::ValueList(elements) = &fc.value else {
        return Ok(fc);
    };

    let mut resolved = Vec::with_capacity(elements.len());
    for source in elements {
        let has_wildcard = source.contains(&PatternPart::AnySequence);
        if has_wildcard && fc.operator == ComparisonOperator::IS {
            return Err(FilterResolutionError::WildcardNotAllowed {
                tag: fc.attribute.clone(),
                value: pattern_to_text(source),
            });
        }

        let values: Vec<String> = vocabulary.iter().filter(|v| matches_pattern(source, v)).cloned().collect();
        if !has_wildcard && values.is_empty() {
            return Err(FilterResolutionError::UnknownPredefValue {
                tag: fc.attribute.clone(),
                value: pattern_to_text(source),
            });
        }
        resolved.push(ResolvedElement { source: source.clone(), values });
    }

    Ok(FilterCondition { value: FilterValue::ValueSet(resolved), ..fc })
}

/// Test if the pattern covers the whole value. Only the wildcard is special, everything else must be equal.
///
/// A literal after a wildcard is searched at its first position: there is no backtracking, so the
/// cost stays low whatever the number of wildcards.
fn matches_pattern(parts: &[PatternPart], value: &str) -> bool {
    let mut rest = value;
    let mut after_wildcard = false;

    for (i, part) in parts.iter().enumerate() {
        match part {
            PatternPart::AnySequence => after_wildcard = true,
            PatternPart::Literal(literal) if !after_wildcard => match rest.strip_prefix(literal.as_str()) {
                Some(r) => rest = r,
                None => return false,
            },
            PatternPart::Literal(literal) if i == parts.len() - 1 => return rest.ends_with(literal.as_str()),
            PatternPart::Literal(literal) => match rest.find(literal.as_str()) {
                Some(position) => {
                    rest = &rest[position + literal.len()..];
                    after_wildcard = false;
                }
                None => return false,
            },
        }
    }
    after_wildcard || rest.is_empty()
}

fn filter_value_kind(v: &FilterValue) -> &'static str {
    match v {
        FilterValue::ValueInt(_) => "ValueInt",
        FilterValue::ValueString(_) => "ValueString",
        FilterValue::ValuePattern(_) => "ValuePattern",
        FilterValue::ValueBool(_) => "ValueBool",
        FilterValue::ValueDate(_) => "ValueDate",
        FilterValue::ValueList(_) => "ValueList",
        FilterValue::ValueSet(_) => "ValueSet",
    }
}

#[cfg(test)]
mod tests {

    // cargo test --color=always --bin document-server filter::type_resolver  [ -- --show-output]

    use std::collections::HashSet;

    use chrono::NaiveDate;
    use dkdto::web_types::TagType;
    use rs_uuid::uuid8;

    use crate::engine::generator::TagDefinition;
    use crate::filter::filter_ast::{ComparisonOperator, FilterCondition, FilterExpressionAST, FilterValue};
    use crate::filter::filter_lexer::LogicalOperator;
    use crate::filter::type_resolver::{
        FilterResolutionError, collect_attribute_names, resolve_filter_value_types,
    };

    fn cond(attribute: &str, operator: ComparisonOperator, value: FilterValue) -> Box<FilterExpressionAST> {
        Box::new(FilterExpressionAST::Condition(FilterCondition {
            key: uuid8(),
            attribute: attribute.to_string(),
            operator,
            value,
        }))
    }

    // TC-F0005-001 — `collect_attribute_names` walks AND/OR trees
    #[test]
    fn ut_f0005_001_collect_attribute_names_walks_tree() {
        let ast = FilterExpressionAST::Logical {
            operator: LogicalOperator::AND,
            leaves: vec![
                cond("birthdate", ComparisonOperator::EQ, FilterValue::ValueString("2025-12-31".to_string())),
                Box::new(FilterExpressionAST::Logical {
                    operator: LogicalOperator::OR,
                    leaves: vec![
                        cond("age", ComparisonOperator::GT, FilterValue::ValueInt(18)),
                        cond("city", ComparisonOperator::EQ, FilterValue::ValueString("Paris".to_string())),
                    ],
                }),
            ],
        };

        let got = collect_attribute_names(&ast);
        let expected: HashSet<String> =
            ["birthdate".to_string(), "age".to_string(), "city".to_string()].into_iter().collect();
        assert_eq!(expected, got);
    }

    // TC-F0005-002 — `resolve_filter_value_types` happy path
    #[test]
    fn ut_f0005_002_resolve_happy_path_rewrites_to_naivedate() {
        let ast = *cond(
            "birthdate",
            ComparisonOperator::EQ,
            FilterValue::ValueString("2025-12-31".to_string()),
        );

        let definitions =
            vec![TagDefinition { tag_names: "birthdate".to_string(), tag_type: TagType::Date, predef_values: None }];

        let resolved = resolve_filter_value_types(ast, definitions).expect("must resolve");

        match &resolved.ast {
            FilterExpressionAST::Condition(fc) => match &fc.value {
                FilterValue::ValueDate(d) => {
                    assert_eq!(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap(), *d);
                }
                other => panic!("Expected ValueDate, got {:?}", other),
            },
            other => panic!("Expected Condition, got {:?}", other),
        }
    }

    // TC-F0005-003 — Invalid date literal is rejected
    #[test]
    fn ut_f0005_003_invalid_date_literal_rejected() {
        for bad in ["2025-13-40", "not-a-date"] {
            let ast = *cond(
                "birthdate",
                ComparisonOperator::EQ,
                FilterValue::ValueString(bad.to_string()),
            );
            let definitions =
                vec![TagDefinition { tag_names: "birthdate".to_string(), tag_type: TagType::Date, predef_values: None }];

            match resolve_filter_value_types(ast, definitions) {
                Err(FilterResolutionError::InvalidDateLiteral { tag, value }) => {
                    assert_eq!("birthdate", tag);
                    assert_eq!(bad, value);
                }
                other => panic!("Expected InvalidDateLiteral for `{}`, got {:?}", bad, other.err()),
            }
        }
    }

    // TC-F0005-004 — Wrong value shape on a Date tag
    #[test]
    fn ut_f0005_004_wrong_value_shape_on_date() {
        let ast = *cond("birthdate", ComparisonOperator::EQ, FilterValue::ValueInt(2025));
        let definitions =
            vec![TagDefinition { tag_names: "birthdate".to_string(), tag_type: TagType::Date, predef_values: None }];

        match resolve_filter_value_types(ast, definitions) {
            Err(FilterResolutionError::IncompatibleValueShape { tag, tag_type, got }) => {
                assert_eq!("birthdate", tag);
                assert_eq!(TagType::Date, tag_type);
                assert_eq!("ValueInt", got);
            }
            other => panic!("Expected IncompatibleValueShape, got {:?}", other.err()),
        }
    }

    // TC-F0005-005 — Non-Date tags pass through unchanged
    #[test]
    fn ut_f0005_005_non_date_tags_pass_through() {
        let ast = FilterExpressionAST::Logical {
            operator: LogicalOperator::AND,
            leaves: vec![
                cond("name", ComparisonOperator::EQ, FilterValue::ValueString("alice".to_string())),
                cond("age", ComparisonOperator::GT, FilterValue::ValueInt(18)),
            ],
        };
        let definitions = vec![
            TagDefinition { tag_names: "name".to_string(), tag_type: TagType::Text, predef_values: None },
            TagDefinition { tag_names: "age".to_string(), tag_type: TagType::Int, predef_values: None },
        ];

        let resolved = resolve_filter_value_types(ast, definitions).expect("must resolve");

        match resolved.ast {
            FilterExpressionAST::Logical { leaves, .. } => {
                assert_eq!(2, leaves.len());
                match &*leaves[0] {
                    FilterExpressionAST::Condition(fc) => match &fc.value {
                        FilterValue::ValueString(s) => assert_eq!("alice", s),
                        other => panic!("expected ValueString, got {:?}", other),
                    },
                    other => panic!("expected Condition, got {:?}", other),
                }
                match &*leaves[1] {
                    FilterExpressionAST::Condition(fc) => match &fc.value {
                        FilterValue::ValueInt(i) => assert_eq!(18, *i),
                        other => panic!("expected ValueInt, got {:?}", other),
                    },
                    other => panic!("expected Condition, got {:?}", other),
                }
            }
            other => panic!("Expected Logical, got {:?}", other),
        }
    }

    // TC-F0005-006 — `ResolvedFilter.definitions` preserves the input
    #[test]
    fn ut_f0005_006_definitions_preserved_in_order() {
        let definitions = vec![
            TagDefinition { tag_names: "name".to_string(), tag_type: TagType::Text, predef_values: None },
            TagDefinition { tag_names: "age".to_string(), tag_type: TagType::Int, predef_values: None },
            TagDefinition { tag_names: "birthdate".to_string(), tag_type: TagType::Date, predef_values: None },
        ];

        let ast = *cond("name", ComparisonOperator::EQ, FilterValue::ValueString("bob".to_string()));

        let resolved = resolve_filter_value_types(ast, definitions).expect("must resolve");

        let names: Vec<&str> = resolved.definitions.iter().map(|d| d.tag_names.as_str()).collect();
        assert_eq!(vec!["name", "age", "birthdate"], names);

        let types: Vec<TagType> = resolved.definitions.iter().map(|d| d.tag_type).collect();
        assert_eq!(vec![TagType::Text, TagType::Int, TagType::Date], types);
    }

    // === UT-F0007 : check and expansion of a list ===

    use crate::filter::analyse_expression;

    fn vocabularies() -> Vec<TagDefinition> {
        let multi = |name: &str, values: &[&str]| TagDefinition {
            tag_names: name.to_string(),
            tag_type: TagType::Multi,
            predef_values: Some(values.iter().map(|v| v.to_string()).collect()),
        };
        vec![
            multi("color", &["BLUE", "GOLD", "GREEN", "RED", "YELLOW"]),
            multi("label", &["50 euros", "50%", "IN_PROGRESS", "INSTALLED", "dit \"or\"", "l'élite", "rouge, vif"]),
        ]
    }

    fn resolve(input: &str) -> Result<FilterValue, FilterResolutionError> {
        let ast = analyse_expression(input).unwrap_or_else(|e| panic!("`{}`: {}", input, e.human_error_message()));
        match resolve_filter_value_types(*ast, vocabularies())?.ast {
            FilterExpressionAST::Condition(fc) => Ok(fc.value),
            other => panic!("Expected a condition, got {:?}", other),
        }
    }

    fn assert_values(input: &str, expected: &[&[&str]]) {
        match resolve(input) {
            Ok(FilterValue::ValueSet(elements)) => {
                let values: Vec<Vec<String>> = elements.into_iter().map(|e| e.values).collect();
                assert_eq!(expected, values.as_slice(), "input `{}`", input);
            }
            other => panic!("Expected a set for `{}`, got {:?}", input, other),
        }
    }

    fn assert_unknown_value(input: &str, expected_value: &str) {
        match resolve(input) {
            Err(FilterResolutionError::UnknownPredefValue { tag, value }) => {
                assert_eq!(("color", expected_value), (tag.as_str(), value.as_str()));
            }
            other => panic!("Expected UnknownPredefValue for `{}`, got {:?}", input, other),
        }
    }

    #[test]
    fn ut_f0007_040_one_entry_per_element() {
        assert_values("(color ANY [G%, RED])", &[&["GOLD", "GREEN"], &["RED"]]);
    }

    #[test]
    fn ut_f0007_041_wildcard_alone() {
        assert_values("(color ANY [%])", &[&["BLUE", "GOLD", "GREEN", "RED", "YELLOW"]]);
    }

    #[test]
    fn ut_f0007_042_suffix() {
        assert_values("(color ANY [%N])", &[&["GREEN"]]);
    }

    #[test]
    fn ut_f0007_043_both_sides() {
        assert_values("(color ANY [%L%])", &[&["BLUE", "GOLD", "YELLOW"]]);
    }

    #[test]
    fn ut_f0007_044_middle() {
        assert_values("(color ANY [G%N])", &[&["GREEN"]]);
    }

    #[test]
    fn ut_f0007_045_zero_character() {
        assert_values("(color ANY [RED%])", &[&["RED"]]);
    }

    #[test]
    fn ut_f0007_046_empty_expansion() {
        assert_values("(color ANY [Z%])", &[&[]]);
    }

    #[test]
    fn ut_f0007_047_empty_list() {
        assert_values("(color ANY [])", &[]);
    }

    #[test]
    fn ut_f0007_048_underscore_is_ordinary() {
        assert_values("(label ANY [IN_%])", &[&["IN_PROGRESS"]]);
    }

    #[test]
    fn ut_f0007_049_letter_case_counts() {
        assert_values("(color ANY [g%])", &[&[]]);
    }

    #[test]
    fn ut_f0007_050_quoted_wildcard() {
        assert_values(r#"(label ANY ["50%"])"#, &[&["50 euros", "50%"]]);
    }

    #[test]
    fn ut_f0007_051_is_accepts_a_literal_percent() {
        assert_values(r#"(label IS ["50#%"])"#, &[&["50%"]]);
    }

    #[test]
    fn ut_f0007_052_unknown_literal() {
        assert_unknown_value("(color ANY [PURPLE])", "PURPLE");
    }

    #[test]
    fn ut_f0007_053_is_checks_its_literals() {
        assert_unknown_value("(color IS [PURPLE])", "PURPLE");
    }

    #[test]
    fn ut_f0007_054_literal_letter_case() {
        assert_unknown_value("(color ANY [red])", "red");
    }

    #[test]
    fn ut_f0007_055_spaces_between_quotes_count() {
        assert_unknown_value(r#"(color ANY [" RED "])"#, " RED ");
    }

    #[test]
    fn ut_f0007_056_is_refuses_wildcards() {
        match resolve("(color IS [G%])") {
            Err(FilterResolutionError::WildcardNotAllowed { tag, value }) => {
                assert_eq!(("color", "G%"), (tag.as_str(), value.as_str()));
            }
            other => panic!("Expected WildcardNotAllowed, got {:?}", other),
        }
    }

    #[test]
    fn ut_f0007_057_a_value_that_is_not_a_list_passes_through() {
        match resolve(r#"(color == "RED")"#) {
            Ok(FilterValue::ValueString(s)) => assert_eq!("RED", s),
            other => panic!("Expected the unchanged string, got {:?}", other),
        }
    }
}
