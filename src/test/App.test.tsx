import { render, screen, fireEvent, waitFor, within } from "@testing-library/react";
import { describe, it, expect, vi, beforeEach } from "vitest";
import App from "../App";
import type {
  ActionResponse,
  AppSnapshot,
  SearchResponse,
  ServiceDetail,
  ServiceLogs,
} from "../types/models";

const invokeMock = vi.fn();
const openDialogMock = vi.fn();
const openUrlMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: (...args: unknown[]) => openDialogMock(...args),
}));

vi.mock("@tauri-apps/plugin-opener", () => ({
  openUrl: (...args: unknown[]) => openUrlMock(...args),
}));

const makeMacSnapshot = (overrides?: Partial<AppSnapshot>): AppSnapshot => ({
  os: "macos",
  packageManagerName: "Homebrew",
  managerPath: "/opt/homebrew/bin/brew",
  prefix: "/opt/homebrew",
  services: [
    {
      id: "postgresql@16",
      name: "PostgreSQL 16",
      status: "started",
      running: true,
      registered: true,
      pid: 4210,
      user: "thienlam",
      logPath: "/opt/homebrew/var/log/postgresql@16.log",
      errorLogPath: "/opt/homebrew/var/log/postgresql@16.err.log",
    },
    {
      id: "redis",
      name: "Redis",
      status: "none",
      running: false,
      registered: false,
      pid: null,
      user: null,
      logPath: "/opt/homebrew/var/log/redis.log",
      errorLogPath: null,
    },
  ],
  catalog: [
    {
      id: "postgresql@16",
      name: "PostgreSQL 16",
      description: "Object-relational database system",
      formula: "postgresql@16",
      note: null,
    },
    {
      id: "mysql",
      name: "MySQL",
      description: "Open-source relational database",
      formula: "mysql",
      note: "MySQL and MariaDB may conflict on port 3306.",
    },
    {
      id: "cerbos",
      name: "Cerbos",
      description: "Stateless authorization policy engine",
      formula: "cerbos/tap/cerbos",
      note: "Third-party tap required.",
    },
  ],
  cerbosStatus: {
    installed: true,
    registered: false,
    running: false,
    loginEnabled: false,
    detail: "Cerbos binary found at /opt/homebrew/bin/cerbos.",
  },
  temporalStatus: {
    installed: true,
    running: true,
    webUiAddress: "http://127.0.0.1:8233",
  },
  message: "Loaded 2 Homebrew services.",
  error: null,
  ...overrides,
});

const makeWindowsMissingScoopSnapshot = (): AppSnapshot => ({
  os: "windows",
  packageManagerName: "Scoop",
  managerPath: null,
  prefix: null,
  services: [],
  catalog: [
    {
      id: "redis",
      name: "Redis",
      description: "In-memory data structure store",
      formula: "redis",
      note: null,
    },
  ],
  cerbosStatus: {
    installed: false,
    registered: false,
    running: false,
    loginEnabled: false,
    detail: "Scoop is not installed.",
  },
  temporalStatus: {
    installed: false,
    running: false,
    webUiAddress: "http://127.0.0.1:8233",
  },
  message: "Scoop not found.",
  error: null,
});

describe("Local Dev Services Dashboard UI", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    openDialogMock.mockReset();
    openUrlMock.mockReset();
  });

  it("renders macOS Homebrew snapshot with sidebar, panels, and service cards", async () => {
    const macSnap = makeMacSnapshot();
    invokeMock.mockResolvedValueOnce(macSnap);

    render(<App />);

    expect(await screen.findByText("Local Dev Services")).toBeInTheDocument();
    expect(screen.getByText("macOS • Homebrew")).toBeInTheDocument();
    expect(screen.getByText("/opt/homebrew/bin/brew")).toBeInTheDocument();

    // User scope info card
    expect(screen.getByText(/Current user scope:/i)).toBeInTheDocument();

    // Cerbos & Temporal panels
    expect(screen.getByText("Cerbos Policy Engine")).toBeInTheDocument();
    expect(screen.getByText("Temporal Local Dev Server")).toBeInTheDocument();

    // Temporal Open Web UI calls plugin-opener
    openUrlMock.mockResolvedValueOnce(undefined);
    fireEvent.click(screen.getByRole("button", { name: /Open Web UI/i }));
    await waitFor(() => {
      expect(openUrlMock).toHaveBeenCalledWith("http://127.0.0.1:8233");
    });

    // Managed service cards
    expect(screen.getByText("PostgreSQL 16")).toBeInTheDocument();
    expect(screen.getByText("PID 4210")).toBeInTheDocument();
    expect(screen.getByText("User: thienlam")).toBeInTheDocument();
    expect(screen.getByText("Starts automatically at login")).toBeInTheDocument();
    expect(
      screen.getByText("Does not start automatically at login"),
    ).toBeInTheDocument();
  });

  it("renders Windows Scoop missing-manager banner and triggers Scoop installer", async () => {
    const winSnap = makeWindowsMissingScoopSnapshot();
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "refresh_snapshot") return winSnap;
      if (cmd === "install_package_manager") {
        return {
          output: "Launching PowerShell Scoop installer...",
          error: null,
        };
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    render(<App />);

    expect(await screen.findByText("Windows • Scoop")).toBeInTheDocument();
    expect(screen.getByText("Scoop wasn't detected")).toBeInTheDocument();
    expect(
      screen.getByText(/without requiring Administrator privileges/i),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Check again/i })).toBeInTheDocument();

    const installBtn = screen.getByRole("button", { name: /Install Scoop/i });
    fireEvent.click(installBtn);

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("install_package_manager");
    });

    // Verify Activity tab captured the output
    fireEvent.click(screen.getByRole("button", { name: /Activity/i }));
    expect(
      await screen.findByText(/Launching PowerShell Scoop installer/i),
    ).toBeInTheDocument();
  });

  it("enforces confirmation dialog on Start/Uninstall while Stop runs directly", async () => {
    const snap = makeMacSnapshot();
    invokeMock.mockImplementation(async (cmd: string, args?: unknown) => {
      if (cmd === "refresh_snapshot") return snap;
      if (cmd === "perform_service_action") {
        return {
          snapshot: snap,
          output: `Executed ${JSON.stringify(args)}`,
          error: null,
        } satisfies ActionResponse;
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    render(<App />);
    await screen.findByText("PostgreSQL 16");

    const articles = screen.getAllByRole("article");
    const pgCard = articles.find((el) =>
      within(el).queryByText("PostgreSQL 16"),
    )!;
    expect(pgCard).toBeTruthy();

    // Stop runs immediately without confirmation dialog
    fireEvent.click(within(pgCard).getByRole("button", { name: /^Stop$/i }));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("perform_service_action", {
        serviceName: "postgresql@16",
        action: "stop",
      });
    });

    // Uninstall opens confirmation dialog first
    fireEvent.click(
      within(pgCard).getByRole("button", { name: /^Uninstall$/i }),
    );

    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText("Uninstall PostgreSQL 16?"),
    ).toBeInTheDocument();

    // Confirm uninstall
    fireEvent.click(
      within(dialog).getByRole("button", { name: /Uninstall Package/i }),
    );

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("perform_service_action", {
        serviceName: "postgresql@16",
        action: "uninstall",
      });
    });
  });

  it("supports Cerbos Start at Login directory selection and confirmation workflow", async () => {
    const snap = makeMacSnapshot();
    openDialogMock.mockResolvedValueOnce("/Users/thienlam/policies");
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "refresh_snapshot") return snap;
      if (cmd === "start_cerbos") {
        return {
          snapshot: snap,
          output: "Started Cerbos at login",
          error: null,
        } satisfies ActionResponse;
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    render(<App />);
    await screen.findByText("Cerbos Policy Engine");

    fireEvent.click(screen.getByRole("button", { name: /Start at Login…/i }));

    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText("Start Cerbos at Login?"),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByText("/Users/thienlam/policies"),
    ).toBeInTheDocument();

    fireEvent.click(
      within(dialog).getByRole("button", { name: /Start Cerbos at Login/i }),
    );

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("start_cerbos", {
        policyDirectory: "/Users/thienlam/policies",
        confirmed: true,
      });
    });
  });

  it("filters local catalog items and performs remote package search", async () => {
    const snap = makeMacSnapshot();
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "refresh_snapshot") return snap;
      if (cmd === "search_packages") {
        return {
          results: [
            {
              id: "rabbitmq",
              name: "rabbitmq",
              description: "AMQP messaging broker",
              formula: "rabbitmq",
              note: null,
            },
          ],
          output: "brew search rabbitmq",
          error: null,
        } satisfies SearchResponse;
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    render(<App />);
    await screen.findByText("PostgreSQL 16");

    // Switch to Catalog tab
    fireEvent.click(screen.getByRole("button", { name: /Catalog/i }));
    expect(
      await screen.findByText("MySQL and MariaDB may conflict on port 3306."),
    ).toBeInTheDocument();

    const searchInput = screen.getByLabelText(
      /Filter catalog or search Homebrew/i,
    );

    // Filter locally to mysql
    fireEvent.change(searchInput, { target: { value: "mysql" } });
    expect(screen.getByText("MySQL")).toBeInTheDocument();
    expect(screen.queryByText("PostgreSQL 16")).not.toBeInTheDocument();

    // Perform remote search for rabbitmq
    fireEvent.change(searchInput, { target: { value: "rabbitmq" } });
    const remoteSearchBtn = screen.getByRole("button", {
      name: /Search Homebrew/i,
    });
    expect(remoteSearchBtn).not.toBeDisabled();
    fireEvent.click(remoteSearchBtn);

    expect(
      await screen.findByText(/Homebrew results for “rabbitmq”/i),
    ).toBeInTheDocument();
    expect(screen.getByText("AMQP messaging broker")).toBeInTheDocument();
  });

  it("opens Details and Logs modals with truncation notice and refresh support", async () => {
    const snap = makeMacSnapshot();
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "refresh_snapshot") return snap;
      if (cmd === "inspect_service") {
        return {
          title: "PostgreSQL 16 Details",
          lines: [
            "Config candidate: /opt/homebrew/var/postgresql@16/postgresql.conf",
            "Role check hint: psql -d postgres -c '\\du'",
            "Listening port: 127.0.0.1:5432",
          ],
        } satisfies ServiceDetail;
      }
      if (cmd === "read_service_logs") {
        return {
          title: "PostgreSQL 16 Logs",
          entries: [
            {
              label: "Output",
              path: "/opt/homebrew/var/log/postgresql@16.log",
              text: "database system is ready to accept connections",
              truncated: true,
            },
          ],
        } satisfies ServiceLogs;
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    render(<App />);
    await screen.findByText("PostgreSQL 16");

    const pgCard = screen
      .getAllByRole("article")
      .find((el) => within(el).queryByText("PostgreSQL 16"))!;

    // Open Details modal
    fireEvent.click(within(pgCard).getByRole("button", { name: /Details/i }));
    const detailsDialog = await screen.findByRole("dialog");
    expect(
      await within(detailsDialog).findByText("PostgreSQL 16 Details"),
    ).toBeInTheDocument();
    expect(
      within(detailsDialog).getByText(/Listening port: 127.0.0.1:5432/),
    ).toBeInTheDocument();

    // Close Details via Escape key
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });

    // Open Logs modal
    fireEvent.click(within(pgCard).getByRole("button", { name: /Logs/i }));
    const logsDialog = await screen.findByRole("dialog");
    expect(
      await within(logsDialog).findByText("PostgreSQL 16 Logs"),
    ).toBeInTheDocument();
    expect(
      within(logsDialog).getByText("Showing the last 128 KiB."),
    ).toBeInTheDocument();
    expect(
      within(logsDialog).getByText(
        "database system is ready to accept connections",
      ),
    ).toBeInTheDocument();

    // Refresh logs inside modal
    fireEvent.click(
      within(logsDialog).getByRole("button", { name: /Refresh/i }),
    );
    await waitFor(() => {
      expect(
        invokeMock.mock.calls.filter((c) => c[0] === "read_service_logs")
          .length,
      ).toBe(2);
    });
  });
});
