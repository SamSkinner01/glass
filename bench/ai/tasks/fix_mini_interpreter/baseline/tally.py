from errors import Diagnostic, TallyError, describe
from evaluator import Machine
from lexer import tokenize
from parsing import parse_program
from pretty import format_program
from resolver import resolve


def run(source: str) -> str:
    """Runs a program and returns what it printed; raises TallyError. If the source has a lexical,
    syntax or name error, nothing runs and the error is "LINE:COLUMN: message". If the program
    fails while it runs, the error is the output printed before the failure, then
    "LINE:COLUMN: message"."""
    try:
        program = parse_program(tokenize(source))
        depths = resolve(program)
    except Diagnostic as d:
        raise TallyError(describe(d)) from None
    machine = Machine(depths)
    try:
        machine.run(program)
    except Diagnostic as d:
        raise TallyError(machine.out + describe(d)) from None
    return machine.out


def format_source(source: str) -> str:
    """Parses a program and writes it in the canonical layout; raises TallyError with
    "LINE:COLUMN: message" for a lexical or syntax error. Names aren't checked."""
    try:
        program = parse_program(tokenize(source))
    except Diagnostic as d:
        raise TallyError(describe(d)) from None
    return format_program(program)
