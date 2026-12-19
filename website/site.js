const menuButton = document.querySelector(".menu-toggle");
const navigation = document.querySelector("#site-nav");

if (menuButton && navigation) {
  const closeMenu = () => {
    menuButton.setAttribute("aria-expanded", "false");
    menuButton.setAttribute("aria-label", "Open navigation");
    navigation.classList.remove("is-open");
  };

  menuButton.addEventListener("click", () => {
    const isOpen = menuButton.getAttribute("aria-expanded") === "true";
    menuButton.setAttribute("aria-expanded", String(!isOpen));
    menuButton.setAttribute("aria-label", isOpen ? "Open navigation" : "Close navigation");
    navigation.classList.toggle("is-open", !isOpen);
  });

  navigation.addEventListener("click", (event) => {
    if (event.target.closest("a")) closeMenu();
  });

  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && menuButton.getAttribute("aria-expanded") === "true") {
      closeMenu();
      menuButton.focus();
    }
  });
}

// Interactive .llir <-> .llh hero workbench tabs
const tabs = document.querySelectorAll(".workbench-tab");
const panes = document.querySelectorAll(".workbench-code");
const footCmd = document.querySelector("#workbench-cmd");

if (tabs.length && panes.length) {
  tabs.forEach((tab) => {
    tab.addEventListener("click", () => {
      const target = tab.dataset.tab;
      tabs.forEach((t) => t.setAttribute("aria-selected", String(t === tab)));
      panes.forEach((p) => {
        p.hidden = p.dataset.pane !== target;
      });
      if (footCmd) {
        footCmd.textContent = target === "llh"
          ? "llirc app.llh -o app"
          : "llirc app.llir -o app";
      }
    });
  });
}

// Copy buttons for code wells and command boxes
document.querySelectorAll("[data-copy], [data-copy-active]").forEach((btn) => {
  btn.addEventListener("click", async () => {
    let text = btn.dataset.copy || "";
    if (btn.hasAttribute("data-copy-active")) {
      const activePane = document.querySelector(".workbench-code:not([hidden])");
      text = activePane ? activePane.textContent.trim() : "";
    }
    if (!text) return;
    try {
      await navigator.clipboard.writeText(text);
      const prev = btn.textContent;
      btn.textContent = "Copied";
      setTimeout(() => {
        btn.textContent = prev;
      }, 1500);
    } catch {
      btn.textContent = "Select & copy";
    }
  });
});
