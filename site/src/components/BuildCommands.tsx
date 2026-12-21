import { Fragment } from "react";
import build from "@/content/build.json";

// Allow wrapping between words without breaking a flag like "--release".
export function BuildCommands({ system }: { system: keyof typeof build }) {
    return build[system].map((line) => (
        <code key={line}>
            {line.split(" ").map((word, index) => (
                <Fragment key={index}>
                    {index > 0 && " "}
                    <span className="term-word">{word}</span>
                </Fragment>
            ))}
        </code>
    ));
}
