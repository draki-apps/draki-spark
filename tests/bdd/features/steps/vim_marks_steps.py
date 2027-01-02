"""Thin step definitions for Vim Normal mode, single-letter marks, Action Drawer, and tiered Escape."""

from __future__ import annotations

from behave import then, when


@when("I enter Vim Normal mode")
def step_enter_normal(context) -> None:
    context.world.launcher.enter_normal_mode()


@when("I press Normal key {string}")
def step_press_normal_key(context, key: str) -> None:
    context.world.launcher.press_key(key)


@when("I pin the selected item to mark slot {string}")
def step_pin_mark(context, slot: str) -> None:
    context.world.launcher.pin_mark(slot)


@when("I click mark chip {string}")
def step_click_mark_chip(context, slot: str) -> None:
    context.world.launcher.click_mark_chip(slot)


@when("I open the action drawer with the keyboard shortcut")
def step_open_drawer_shortcut(context) -> None:
    context.world.launcher.toggle_drawer_shortcut()


@when("I toggle the action drawer with the keyboard shortcut")
def step_toggle_drawer_shortcut(context) -> None:
    context.world.launcher.toggle_drawer_shortcut()


@when("I press Escape in the launcher")
def step_press_launcher_escape(context) -> None:
    context.world.launcher.press_key("escape")


@when("I filter the action drawer by {string}")
def step_filter_drawer(context, query: str) -> None:
    context.world.drawer.filter(query)


@when("I enter Vim Normal mode inside the action drawer")
def step_drawer_normal_mode(context) -> None:
    context.world.drawer.enter_normal_mode()


@when("I move down and up inside the action drawer")
def step_drawer_move(context) -> None:
    context.world.drawer.require_min_actions(2)
    context.world.drawer.move_down()
    context.world.drawer.move_up()


@when("I press Escape inside the action drawer")
def step_drawer_escape(context) -> None:
    context.world.drawer.press_key("escape")


@then("Vim Normal mode shows Leap badges without duplicate Option-digit badges")
def step_normal_leap_no_option_digits(context) -> None:
    context.world.assert_normal_mode_leap_without_option_digits()


@then("the query bar displays mark chips {string}")
def step_mark_chips(context, slots: str) -> None:
    context.world.wait_mark_chips([part.strip() for part in slots.split(",") if part.strip()])


@then("the action drawer is open")
def step_drawer_is_open(context) -> None:
    context.world.drawer.wait_open()


@then("the action drawer lists an action containing {string}")
def step_drawer_lists_action(context, expected: str) -> None:
    context.world.wait_drawer_actions_contain(expected)


@then("the action drawer is closed while the launcher remains open")
def step_drawer_closed_launcher_open(context) -> None:
    context.world.drawer.wait_closed()
    context.world.launcher.wait_for_node("spark-query")


@then("the action drawer is closed while the split preview remains open")
def step_drawer_closed_preview_open(context) -> None:
    context.world.drawer.wait_closed()
    context.world.preview.wait_visible()


@then("the split preview is closed while the active trigger remains open")
def step_preview_closed_trigger_open(context) -> None:
    context.world.preview.wait_hidden()
    context.world.launcher.wait_for_node("spark-trigger-pill")


@then("the active trigger is cleared while the launcher remains open")
def step_trigger_cleared_launcher_open(context) -> None:
    context.world.launcher.wait_until_gone("spark-trigger-pill")
    context.world.launcher.wait_for_node("spark-query")
