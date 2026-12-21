import { cn } from "@/lib/cn";

interface SectionHeadingProps {
    id: string;
    text: string;
    className?: string;
}

export function SectionHeading({ id, text, className }: SectionHeadingProps) {
    return (
        <h2 id={id} className={cn("heading text-[34px] md:text-[52px]", className)}>
            {text}
        </h2>
    );
}
