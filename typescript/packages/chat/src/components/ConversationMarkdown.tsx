import ReactMarkdown from "react-markdown";
import remarkBreaks from "remark-breaks";
import remarkGfm from "remark-gfm";
import classes from "./ConversationBody.module.css";
import type { ReactElement } from "react";

export function ConversationMarkdown({
  text,
  preserveLineBreaks = false,
}: {
  text: string;
  preserveLineBreaks?: boolean;
}): ReactElement {
  return (
    <div className={classes.markdown}>
      <ReactMarkdown
        remarkPlugins={
          preserveLineBreaks ? [remarkGfm, remarkBreaks] : [remarkGfm]
        }
        skipHtml
        components={{
          a: (props) => (
            <a {...props} target="_blank" rel="noopener noreferrer" />
          ),
          img: ({ alt }) => <span>{alt}</span>,
        }}
      >
        {text}
      </ReactMarkdown>
    </div>
  );
}
