// Read at every start. More than this belongs into the profile itself (--setup).
// Only the page (chrome/userChrome.css), fitted to the screen (chrome/userContent.css); touchveil-firefox --setup turns it off.
user_pref("toolkit.legacyUserProfileCustomizations.stylesheets", true);
// Everything a finger has to hit a little larger.
user_pref("layout.css.devPixelsPerPx", "1.2");
user_pref("dom.w3c_touch_events.enabled", 1);
// Only fingers (coarse, no hover), whatever touchveil-window does with the mouse pointer.
user_pref("ui.primaryPointerCapabilities", 1);
user_pref("ui.allPointerCapabilities", 1);
// There are no tabs to switch between: links open in the same view.
user_pref("browser.link.open_newwindow", 1);
user_pref("browser.link.open_newwindow.override.external", 1);
user_pref("browser.link.open_newwindow.restriction", 0);
user_pref("browser.startup.page", 1);
user_pref("browser.sessionstore.resume_from_crash", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("full-screen-api.warning.timeout", 0);
user_pref("full-screen-api.transition-duration.enter", "0 0");
user_pref("full-screen-api.transition-duration.leave", "0 0");
// Memory: no spare processes for tabs that never come, no pages kept for going back
// (YouTube does not leave its page), no new tab page.
user_pref("dom.ipc.processPrelaunch.enabled", false);
user_pref("browser.sessionhistory.max_total_viewers", 0);
user_pref("browser.newtab.preload", false);
user_pref("browser.newtabpage.enabled", false);
// Nothing in the background that this app has no use for.
user_pref("browser.sessionstore.interval", 600000);
user_pref("browser.ml.enable", false);
user_pref("browser.translations.enable", false);
user_pref("app.normandy.enabled", false);
user_pref("toolkit.telemetry.unified", false);
user_pref("datareporting.healthreport.uploadEnabled", false);
