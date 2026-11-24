"""Verify Omarchy detection and live theming in the real Tauri window via headless.sh."""
import shutil
import time
from pathlib import Path

from selenium.webdriver.common.by import By

from ui_common import app, go, js, scratch, shot, wait

FIXTURES = Path(__file__).resolve().parents[3] / "crates/pp-desktop/tests/omarchy"
profile = scratch("pp-polish-omarchy-")
current = profile / "config/omarchy/current"
current.mkdir(parents=True)
theme = current / "theme"
selector = "[role=radiogroup][aria-label='Default colour source'] [data-value=omarchy]"


def stage(name, destination):
    shutil.copytree(FIXTURES / name / "theme", destination)


def tokens(driver):
    return js(driver, """
        const root = document.documentElement;
        return [root.dataset.ppMode, root.style.getPropertyValue('--md-sys-color-primary')];
    """)


def wait_for_source(driver):
    wait(driver, "return !!document.querySelector(arguments[0])", 20, selector)


def capture_theme(driver, name):
    # Capture the settled scheme, keeping the page heading in view.
    js(driver, "document.querySelector('#settings-panel').closest('.pp-main').scrollTop = 0")
    wait(driver, """
        getComputedStyle(document.documentElement).getPropertyValue('--md-sys-color-primary');
        return !document.documentElement.getAnimations().some(animation => animation.playState === 'running');
    """)
    shot(driver, name)


with app(profile=profile, mock=True) as driver:
    go(driver, "/settings?section=appearance")
    wait_for_source(driver)
    # The demo library opens with a cover. Exercise the base colour source with cover colours off.
    driver.find_element(
        By.XPATH, "//*[@aria-label='Now playing colour source']//button[normalize-space()='Disabled']",
    ).click()
    wait(driver, "return document.querySelector('.pp-preview .source').textContent.includes('default colour source')")
    js(driver, "document.querySelector('#settings-panel').closest('.pp-main').scrollTop = 0")
    chip = driver.find_element(By.CSS_SELECTOR, selector)
    assert chip.text.strip() == "Omarchy theme" and chip.get_attribute("aria-disabled") == "true"
    assert "No active Omarchy theme found." in driver.find_element(By.ID, "settings-panel").text
    capture_theme(driver, "polish-omarchy-unavailable.png")
    print("PASS Omarchy chip visible and disabled with an inline reason when the palette is absent", flush=True)

    stage("tokyo-night", current / "next")
    (current / "next").rename(theme)
    wait(driver, "return !document.querySelector(arguments[0]).hasAttribute('aria-disabled')", 15, selector)
    assert chip.get_attribute("aria-checked") == "false"
    chip.click()
    wait(driver, """
        return document.documentElement.dataset.ppMode === 'dark'
            && document.querySelector(arguments[0]).getAttribute('aria-checked') === 'true';
    """, 15, selector)
    assert "#7aa2f7" in driver.find_element(By.ID, "settings-panel").text.lower()
    before = tokens(driver)
    capture_theme(driver, "polish-omarchy-tokyo-night.png")

    stage("catppuccin-latte", current / "next")
    started = time.monotonic()
    theme.rename(current / "previous")
    (current / "next").rename(theme)
    wait(driver, """
        return document.documentElement.dataset.ppMode === 'light'
            && document.documentElement.style.getPropertyValue('--md-sys-color-primary') !== arguments[0];
    """, 15, before[1])
    assert "#1e66f5" in driver.find_element(By.ID, "settings-panel").text.lower()
    print(f"PASS same window re-themed after directory replacement in {1000 * (time.monotonic() - started):.0f} ms: {before} -> {tokens(driver)}", flush=True)
    capture_theme(driver, "polish-omarchy-latte.png")

    theme.rename(current / "inactive")
    wait(driver, """
        const chip = document.querySelector(arguments[0]);
        return chip.getAttribute('aria-disabled') === 'true' &&
            document.querySelector('#settings-panel').textContent.includes('Using the Verdigris seed.');
    """, 15, selector)
    assert "#3e9e8f" in driver.find_element(By.ID, "settings-panel").text.lower()
    print("PASS removing the selected Omarchy palette restored the Verdigris seed with a visible explanation", flush=True)
