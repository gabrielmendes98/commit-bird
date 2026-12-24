// Display-only fixtures for the Windows example. No profile URLs or external data sources.
export const accounts = {
    mira: { login: "mira-commit-bird-demo", name: "Mira" },
    leo: { login: "leo-commit-bird-demo", name: "Leo" },
} as const;

type Account = keyof typeof accounts;

export interface Organization {
    id: string;
    name: string;
    account: Account;
    role: "owner" | "member";
    // Only the organizations already in the rail have project and ticket data.
    sample?: { number: number; assignee: Account };
}

// The Code example follows this ticket from Amber's board.
export const checkoutTicket = { number: 24, assignee: "leo" } as const;

export const organizations: readonly Organization[] = [
    {
        id: "amber",
        name: "amber-demo",
        account: "mira",
        role: "owner",
        sample: checkoutTicket,
    },
    {
        id: "tide",
        name: "tide-demo",
        account: "mira",
        role: "member",
        sample: { number: 12, assignee: "mira" },
    },
    { id: "fern", name: "fern-demo", account: "mira", role: "member" },
    { id: "coast", name: "coast-demo", account: "leo", role: "owner" },
];
