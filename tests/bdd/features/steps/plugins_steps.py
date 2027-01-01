"""Thin step definitions for mocked-I/O WASM plugins, inline controls, and snippet fill."""

from __future__ import annotations

from behave import then, when


@when("I fill snippet field {int} with {string}")
def step_fill_snippet_field(context, index: int, value: str) -> None:
    context.world.launcher.fill_snippet_field(index, value)


@when("I click the inline toggle for {string}")
def step_click_inline_toggle(context, row_title: str) -> None:
    context.world.launcher.click_inline_toggle(row_title)


@then("the snippet preview shows {string}")
def step_snippet_preview_shows(context, expected: str) -> None:
    context.world.wait_snippet_preview(expected)
