import { fireEvent, render, screen } from "@testing-library/react";
import { Banner, Footer, Header, initial } from "./Header";
import { isDark, nextTheme, saveTheme, savedTheme } from "./theme";

afterEach(() => localStorage.clear());

test("avatar initial falls back to S", () => {
  expect(initial("support desk")).toBe("S");
  expect(initial("  billing")).toBe("B");
  expect(initial("")).toBe("S");
  expect(initial(undefined)).toBe("S");
});

test("theme cycles system, light, dark and is saved", () => {
  expect(savedTheme()).toBe("system");
  expect(nextTheme("system")).toBe("light");
  expect(nextTheme("light")).toBe("dark");
  expect(nextTheme("dark")).toBe("system");
  saveTheme("dark");
  expect(savedTheme()).toBe("dark");
  saveTheme("system");
  expect(savedTheme()).toBe("system");
  expect(isDark("dark")).toBe(true);
  expect(isDark("light")).toBe(false);
});

test("a garbage saved theme means system", () => {
  localStorage.setItem("studio-chat-theme", "neon");
  expect(savedTheme()).toBe("system");
});

test("header shows the team and its buttons call back", () => {
  const onTheme = vi.fn();
  const onNewChat = vi.fn();
  render(<Header team={{ name: "Support desk", description: "Refunds" }} theme="system" onTheme={onTheme} onNewChat={onNewChat} />);
  expect(screen.getByRole("heading", { name: "Support desk" })).toBeInTheDocument();
  expect(screen.getByText("Refunds")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "New chat" }));
  fireEvent.click(screen.getByRole("button", { name: "Theme: system" }));
  expect(onNewChat).toHaveBeenCalledOnce();
  expect(onTheme).toHaveBeenCalledOnce();
});

test("the language picker shows only when the team offers languages", () => {
  const onLanguage = vi.fn();
  const base = { team: { name: "Desk" }, theme: "system" as const, onTheme: () => {}, onNewChat: () => {} };
  const { rerender } = render(<Header {...base} />);
  expect(screen.queryByRole("combobox", { name: "Language" })).not.toBeInTheDocument();
  rerender(
    <Header
      {...base}
      languages={[
        { code: "en-IN", name: "English" },
        { code: "hi-IN", name: "Hindi" },
      ]}
      language="en-IN"
      onLanguage={onLanguage}
    />,
  );
  const picker = screen.getByRole("combobox", { name: "Language" });
  expect(picker).toHaveValue("en-IN");
  fireEvent.change(picker, { target: { value: "hi-IN" } });
  expect(onLanguage).toHaveBeenCalledWith("hi-IN");
});
test("the stop button shows only while speaking", () => {
  const onStop = vi.fn();
  const base = { team: { name: "Desk" }, theme: "system" as const, onTheme: () => {}, onNewChat: () => {} };
  const { rerender } = render(<Header {...base} onStop={onStop} />);
  expect(screen.queryByRole("button", { name: "Stop speaking" })).not.toBeInTheDocument();
  rerender(<Header {...base} speaking onStop={onStop} />);
  fireEvent.click(screen.getByRole("button", { name: "Stop speaking" }));
  expect(onStop).toHaveBeenCalledOnce();
});
test("header without a team shows a plain title", () => {
  render(<Header team={null} theme="dark" onTheme={() => {}} onNewChat={() => {}} />);
  expect(screen.getByRole("heading", { name: "Chat" })).toBeInTheDocument();
});

test("banner is an alert and footer says the tool is unofficial", () => {
  render(
    <>
      <Banner>Something broke</Banner>
      <Footer />
    </>,
  );
  expect(screen.getByRole("alert")).toHaveTextContent("Something broke");
  expect(screen.getByText(/unofficial/)).toBeInTheDocument();
});
