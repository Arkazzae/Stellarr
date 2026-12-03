import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { ProfileProvider, useProfileContext } from "./ProfileProvider";

function Probe() {
  const profile = useProfileContext();
  return (
    <div>
      <button type="button" onClick={(event) => profile.toggle("ada", event.currentTarget)}>
        Ada
      </button>
      <button
        type="button"
        onClick={(event) => profile.toggle("a-dice", event.currentTarget, { kind: "bot", name: "Dice" })}
      >
        Dice
      </button>
      <output aria-label="person">{profile.open?.userId ?? "closed"}</output>
      <output aria-label="integration">
        {profile.integration === null ? "closed" : `${profile.integration.authorId} ${profile.integration.kind} ${profile.integration.name}`}
      </output>
    </div>
  );
}

function setup() {
  render(
    <ProfileProvider>
      <Probe />
    </ProfileProvider>,
  );
  return userEvent.setup();
}

const person = () => screen.getByLabelText("person");
const integration = () => screen.getByLabelText("integration");

describe("ProfileProvider and the card of a webhook or a bot", () => {
  it("opens the card of an integration and not a person's, naming what the message said", async () => {
    const user = setup();

    await user.click(screen.getByRole("button", { name: "Dice" }));

    expect(integration()).toHaveTextContent("a-dice bot Dice");
    expect(person()).toHaveTextContent("closed");
  });

  it("never holds a person's card and an integration's together", async () => {
    const user = setup();

    await user.click(screen.getByRole("button", { name: "Ada" }));
    await user.click(screen.getByRole("button", { name: "Dice" }));
    expect(person()).toHaveTextContent("closed");
    expect(integration()).toHaveTextContent("a-dice");

    await user.click(screen.getByRole("button", { name: "Ada" }));
    expect(person()).toHaveTextContent("ada");
    expect(integration()).toHaveTextContent("closed");
  });

  it("closes the card when the same name is used again", async () => {
    const user = setup();

    await user.click(screen.getByRole("button", { name: "Dice" }));
    await user.click(screen.getByRole("button", { name: "Dice" }));

    expect(integration()).toHaveTextContent("closed");
  });
});
