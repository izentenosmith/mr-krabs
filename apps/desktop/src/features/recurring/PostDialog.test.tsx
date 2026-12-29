import { render, screen } from "@testing-library/react";
import type { MemberDto, OccurrenceDto, RuleSplitDto } from "@mr-krabs/api-client";
import { percent } from "@/test/percent";

import { PostDialog } from "./PostDialog";

const occurrence: OccurrenceDto = {
  ruleId: "r-rent",
  ruleName: "Arriendo",
  kind: "bill",
  date: "2026-11-05",
  windowEnd: "2026-11-05",
  currency: "CLP",
  expected: { mode: "exact", amount: { minor: "650000", currency: "CLP", display: "$650.000" } },
  overdue: false,
  actionable: true,
  ruleNextDate: "2026-11-05",
};
const ana: MemberDto = { id: "m-1", displayName: "Ana Prueba", color: "member_a" };
const split: RuleSplitDto = {
  mode: "percent",
  parts: [
    { memberId: "m-1", participantId: null, participantName: null, weight: percent(6000, "60,0 %"), weightText: "60" },
    { memberId: "m-2", participantId: null, participantName: null, weight: percent(4000, "40,0 %"), weightText: "40" },
  ],
};

function renderPost(members: MemberDto[]) {
  render(
    <PostDialog
      occurrence={occurrence}
      candidates={{ status: "ok", items: [] }}
      split={split}
      members={members}
      onCancel={() => {}}
      onPost={vi.fn()}
      onLink={vi.fn()}
    />,
  );
}

// R1 F15: the weights line names every person, or is not shown.
describe("Registrar's weights line", () => {
  it("is not shown while a member it names is unknown", () => {
    renderPost([ana]);
    expect(screen.queryByText(/Se reparte:/)).not.toBeInTheDocument();
  });
});
