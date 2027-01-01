"""Thin steps for the GPUI launcher window."""

from __future__ import annotations

from behave import then, when


@when("the Spark launcher is on screen")
def step_ready(context) -> None:
    context.gui_driver.wait_until_ready()


@when("the user types {string} into the launcher")
def step_type(context, text: str) -> None:
    context.gui_driver.type_query(text)


@then("the launcher shows the {string} pill")
def step_pill(context, label: str) -> None:
    context.gui_driver.require_pill(label)


@then("the launcher shows text {string}")
def step_text(context, text: str) -> None:
    context.gui_driver.require_text(text)


@then("the path preview offers Reveal and Copy Path")
def step_path(context) -> None:
    context.gui_driver.require_path_actions()


@when("the user opens launcher settings")
def step_settings(context) -> None:
    context.gui_driver.open_settings()


@when("the user chooses the light theme and the dark theme")
def step_theme(context) -> None:
    context.gui_driver.choose_themes()


@when("the user opens settings tab {string}")
def step_settings_tab(context, test_id: str) -> None:
    context.gui_driver.open_settings_tab(test_id)


@when("the user toggles the {string} plugin off and on")
def step_toggle(context, plugin_name: str) -> None:
    context.gui_driver.toggle_plugin_off_and_on(plugin_name)


@when("the user presses Escape")
def step_escape(context) -> None:
    context.gui_driver.press_escape()


@then("launcher settings are closed")
def step_closed(context) -> None:
    context.gui_driver.require_settings_closed()
