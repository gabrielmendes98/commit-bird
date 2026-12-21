import type { ReactNode } from "react";
import { cn } from "@/lib/cn";
import { Icon } from "./Icon";

interface ButtonLinkProps {
    href: string;
    className?: string;
    children: ReactNode;
}

export function ButtonLink({ href, className, children }: ButtonLinkProps) {
    return (
        <a
            href={href}
            className={cn(
                "btn inline-flex min-h-12 items-center justify-center gap-3 rounded-[10px] px-6 leading-none font-semibold whitespace-nowrap",
                className,
            )}
        >
            {children}
            <Icon name="out" />
        </a>
    );
}
