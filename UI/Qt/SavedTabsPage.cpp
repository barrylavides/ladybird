/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/JsonArray.h>
#include <AK/JsonObject.h>
#include <AK/JsonValue.h>
#include <LibURL/InternalURLs.h>
#include <LibURL/Parser.h>
#include <UI/Qt/Application.h>
#include <UI/Qt/BrowserWindow.h>
#include <UI/Qt/SavedTabsPage.h>
#include <UI/Qt/StringUtils.h>
#include <UI/Qt/Tab.h>
#include "TabSaverFFI.h"

#include <QPointer>

namespace Ladybird {

TabSaverBridge::TabSaverBridge(ByteString const& data_directory)
    : m_handle(TabSaverFFI::tab_saver_create(data_directory.characters()))
{
}

TabSaverBridge::~TabSaverBridge()
{
    if (m_handle) {
        TabSaverFFI::tab_saver_destroy(m_handle);
        m_handle = nullptr;
    }
}

void TabSaverBridge::register_page(SavedTabsPage& page)
{
    m_pages.append(&page);
}

void TabSaverBridge::unregister_page(SavedTabsPage& page)
{
    m_pages.remove_all_matching([&](SavedTabsPage* candidate) {
        return candidate == &page;
    });
}

void TabSaverBridge::open_saved_tabs_page()
{
    Application::the().activate_or_open_tab_with_url(URL::about_savedtabs());
}

void TabSaverBridge::collapse_tabs(BrowserWindow& window, Vector<Tab*> const& candidate_tabs, bool open_saved_tabs_page_after)
{
    if (!m_handle) {
        if (open_saved_tabs_page_after)
            open_saved_tabs_page();
        return;
    }

    if (window.is_private() == WebView::IsPrivate::Yes)
        return;

    JsonArray tabs_payload;
    Vector<QPointer<Tab>> tabs_to_close;

    for (auto* tab : candidate_tabs) {
        if (!tab || tab->is_pinned())
            continue;

        URL::URL url = tab->is_loaded() ? tab->view().url() : tab->url();
        if (url == URL::about_savedtabs())
            continue;

        String title;
        if (tab->is_loaded() && !tab->view().title().is_empty()) {
            title = tab->view().title().to_utf8();
        } else {
            auto qt_title = tab->title();
            if (!qt_title.isEmpty())
                title = ak_string_from_qstring(qt_title);
        }

        JsonObject tab_obj;
        tab_obj.set("url"sv, url.serialize());
        tab_obj.set("title"sv, title);
        tabs_payload.must_append(move(tab_obj));
        tabs_to_close.append(QPointer<Tab>(tab));
    }

    if (tabs_payload.is_empty()) {
        if (open_saved_tabs_page_after)
            open_saved_tabs_page();
        return;
    }

    auto serialized_tabs = tabs_payload.serialized().to_byte_string();
    auto* raw_response = TabSaverFFI::tab_saver_collapse_tabs(m_handle, serialized_tabs.characters());
    ByteString response_json = raw_response ? ByteString { raw_response } : ByteString {};
    TabSaverFFI::tab_saver_free_string(raw_response);

    // Open or focus about:savedtabs before closing if requested, or if closing these tabs would leave the window empty.
    if (open_saved_tabs_page_after || static_cast<int>(tabs_to_close.size()) >= window.tab_count())
        open_saved_tabs_page();

    for (auto const& tab_ptr : tabs_to_close) {
        if (!tab_ptr)
            continue;
        auto index = window.tab_index(tab_ptr.data());
        if (index >= 0)
            window.close_tab_without_keeping_it(index);
    }

    dispatch_response(nullptr, response_json);
}

void TabSaverBridge::collapse_active_window_tabs()
{
    if (!m_handle) {
        open_saved_tabs_page();
        return;
    }

    auto& window = Application::the().active_window();
    Vector<Tab*> candidates;
    for (int i = 0; i < window.tab_count(); ++i)
        candidates.append(window.tab_at(i));

    collapse_tabs(window, candidates, true);
}

void TabSaverBridge::collapse_tab(BrowserWindow& window, Tab& tab)
{
    Vector<Tab*> candidates;
    candidates.append(&tab);
    collapse_tabs(window, candidates, false);
}

void TabSaverBridge::collapse_tabs_to_left(BrowserWindow& window, Tab& anchor_tab)
{
    auto anchor_index = window.tab_index(&anchor_tab);
    if (anchor_index <= 0)
        return;

    if (auto* current = window.current_tab(); current && window.tab_index(current) < anchor_index && !current->is_pinned()
        && (current->is_loaded() ? current->view().url() : current->url()) != URL::about_savedtabs())
        window.activate_tab(anchor_index);

    Vector<Tab*> candidates;
    for (int i = 0; i < anchor_index; ++i)
        candidates.append(window.tab_at(i));

    collapse_tabs(window, candidates, false);
}

void TabSaverBridge::collapse_tabs_to_right(BrowserWindow& window, Tab& anchor_tab)
{
    auto anchor_index = window.tab_index(&anchor_tab);
    if (anchor_index < 0 || anchor_index >= window.tab_count() - 1)
        return;

    if (auto* current = window.current_tab(); current && window.tab_index(current) > anchor_index && !current->is_pinned()
        && (current->is_loaded() ? current->view().url() : current->url()) != URL::about_savedtabs())
        window.activate_tab(anchor_index);

    Vector<Tab*> candidates;
    for (int i = anchor_index + 1; i < window.tab_count(); ++i)
        candidates.append(window.tab_at(i));

    collapse_tabs(window, candidates, false);
}

void TabSaverBridge::handle_webui_message(SavedTabsPage& sender, String const& name, JsonValue const& data)
{
    if (!m_handle)
        return;

    auto name_bytes = name.to_byte_string();
    auto data_bytes = data.serialized().to_byte_string();
    auto* raw_response = TabSaverFFI::tab_saver_handle_message(m_handle, name_bytes.characters(), data_bytes.characters());
    ByteString response_json = raw_response ? ByteString { raw_response } : ByteString {};
    TabSaverFFI::tab_saver_free_string(raw_response);

    dispatch_response(&sender, response_json);
}

void TabSaverBridge::dispatch_response(SavedTabsPage* sender, ByteString const& response_json)
{
    auto parsed = JsonValue::from_string(response_json);
    if (parsed.is_error() || !parsed.value().is_object())
        return;

    auto const& object = parsed.value().as_object();

    if (auto open_urls = object.get_array("open_urls"sv); open_urls.has_value() && !open_urls->is_empty()) {
        Vector<URL::URL> urls;
        open_urls->for_each([&](JsonValue const& value) {
            if (!value.is_string())
                return;
            if (auto url = URL::Parser::basic_parse(value.as_string()); url.has_value())
                urls.append(url.release_value());
        });

        if (!urls.is_empty()) {
            auto open_target = object.get_string("open_target"sv).value_or("new_tab"_string);
            if (open_target == "new_window"sv) {
                Application::the().new_window(urls, Application::the().configuration_for_new_window());
            } else {
                auto& window = Application::the().active_window();
                bool first = true;
                for (auto const& url : urls) {
                    auto activate = first ? Web::HTML::ActivateTab::Yes : Web::HTML::ActivateTab::No;
                    window.new_tab_from_url(url, activate, BrowserWindow::TabLocation::end());
                    first = false;
                }
            }
        }
    }

    if (sender) {
        if (auto export_text = object.get_string("export_text"sv); export_text.has_value())
            sender->send_to_page("exportText"_string, JsonValue { *export_text });
    }

    if (auto state = object.get("state"sv); state.has_value()) {
        for (auto* page : m_pages)
            page->send_to_page("stateUpdated"_string, *state);
    }
}

SavedTabsPage::SavedTabsPage(u64 web_ui_id, TabSaverBridge& bridge)
    : WebUIPage(web_ui_id)
    , m_bridge(bridge)
{
    m_bridge.register_page(*this);
}

SavedTabsPage::~SavedTabsPage()
{
    m_bridge.unregister_page(*this);
}

void SavedTabsPage::received_message(String const& name, JsonValue const& data)
{
    m_bridge.handle_webui_message(*this, name, data);
}

}
