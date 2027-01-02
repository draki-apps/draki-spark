"""Thin step definitions for launcher search, file browsing, preview, buffer, and context switcher."""

from __future__ import annotations

from behave import then, when


@when("I search for {string}")
def step_search(context, query: str) -> None:
    context.world.launcher.search(query)


@when("I clear the launcher query")
def step_clear_query(context) -> None:
    context.world.launcher.clear_query()


@when("I browse the scenario workspace directory")
def step_browse_workspace(context) -> None:
    context.world.browse_work_dir()


@when("I select the next launcher item")
def step_select_next(context) -> None:
    context.world.launcher.select_next()


@when("I activate the selected launcher item")
def step_activate_selected(context) -> None:
    context.world.launcher.activate_selected()


@when("I stage the selected file into the file buffer")
def step_stage_buffer(context) -> None:
    context.world.launcher.toggle_buffer_selected()


@when("I toggle Live Grep flag {int}")
def step_toggle_rg_flag(context, slot: int) -> None:
    context.world.launcher.toggle_rg_flag(slot)


@when("I cycle the Tab ring forward")
def step_cycle_tab_forward(context) -> None:
    context.world.launcher.cycle_tab()


@when("I cycle the Tab ring backward")
def step_cycle_tab_backward(context) -> None:
    context.world.launcher.cycle_shift_tab()


@when("I click context tool pill {string}")
def step_click_context_tool_pill(context, label: str) -> None:
    context.world.switcher.click_pill(label)


@when("I click the context tool cycle button")
def step_click_context_cycle_button(context) -> None:
    context.world.switcher.click_cycle_button()


@when("I toggle the split preview with the keyboard shortcut")
def step_toggle_split_preview_shortcut(context) -> None:
    context.world.launcher.toggle_preview_shortcut()


@when("I open the split preview from the footer button")
def step_open_split_preview_footer(context) -> None:
    context.world.preview.open_via_footer()


@when("I close the split preview via the preview header button")
def step_close_split_preview_header(context) -> None:
    context.world.preview.close_via_header()


@when("I close the split preview via the footer close button")
def step_close_split_preview_footer(context) -> None:
    context.world.preview.close_via_footer()


@then("the stacked context switcher lists tools {string}")
def step_stacked_context_tools(context, tools: str) -> None:
    expected = [part.strip() for part in tools.split(",") if part.strip()]
    context.world.switcher.wait_tools(expected)


@then("the active stacked context tool is {string}")
def step_active_stacked_context_tool(context, expected: str) -> None:
    context.world.switcher.wait_active_tool(expected)


@then("the rich detail preview shows body text {string}")
def step_rich_preview_body_text(context, expected: str) -> None:
    context.world.preview.wait_rich_detail_text(expected)


@then("the rich detail preview shows stat {string}")
def step_rich_preview_stat(context, expected: str) -> None:
    context.world.preview.wait_stats_contain(expected)


@then("the first launcher result is {string}")
def step_first_result(context, expected: str) -> None:
    context.world.wait_first_result(expected)


@then("launcher result {string} appears before {string}")
def step_result_precedes(context, first: str, second: str) -> None:
    context.world.wait_result_precedes(first, second)


@then("the trigger pill shows {string}")
def step_trigger_pill(context, label: str) -> None:
    context.world.launcher.require_pill(label)


@then("the preview pane renders an in-window image with no extra popup window")
def step_preview_image_single_window(context) -> None:
    context.world.wait_preview_image_in_single_window()


@then("the directory preview lists {string}")
def step_dir_preview_lists(context, entry_name: str) -> None:
    context.world.wait_directory_preview_entry(entry_name)


@then("path actions are visible in the footer")
def step_path_actions_visible(context) -> None:
    context.world.launcher.require_path_actions()


@then("the buffer pill shows {string}")
def step_buffer_pill(context, expected: str) -> None:
    context.world.wait_buffer_pill(expected)


@then("the context path pill contains {string}")
def step_context_path_pill(context, expected: str) -> None:
    context.world.wait_path_pill(expected)


@then("the grep preview highlights {string}")
def step_grep_highlights(context, expected: str) -> None:
    context.world.wait_grep_highlights(expected)


@then("the launcher displays {int} results")
def step_result_count(context, count: int) -> None:
    context.world.wait_result_count(count)
