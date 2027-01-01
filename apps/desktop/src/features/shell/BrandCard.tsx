import type { ReactNode } from "react";

interface BrandCardProps {
  title: string;
  titleId?: string;
  /** Beside the card, not in it. */
  corner?: ReactNode;
  children: ReactNode;
}

/** The whole window as one centred card, with the brand mark above the title (MASTER §5.2, §5.7). */
export function BrandCard({ title, titleId, corner, children }: BrandCardProps) {
  return (
    <main className="bg-background flex min-h-screen items-center justify-center p-8">
      {corner}
      <div className="bg-card text-card-foreground w-full max-w-md rounded-lg border p-6">
        <img src="/favicon.png" alt="" className="mb-4 size-10" />
        <h1 id={titleId} className="text-xl font-semibold">
          {title}
        </h1>
        {children}
      </div>
    </main>
  );
}
