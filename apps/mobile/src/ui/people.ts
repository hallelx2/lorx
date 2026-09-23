// The design's avatars (design-source/assets/people). Fixtures refer to people by file name.
export const PEOPLE = {
  "men-11": require("../../assets/people/men-11.jpg"),
  "men-32": require("../../assets/people/men-32.jpg"),
  "men-46": require("../../assets/people/men-46.jpg"),
  "men-75": require("../../assets/people/men-75.jpg"),
  "women-21": require("../../assets/people/women-21.jpg"),
  "women-44": require("../../assets/people/women-44.jpg"),
  "women-65": require("../../assets/people/women-65.jpg"),
  "women-68": require("../../assets/people/women-68.jpg"),
  "women-79": require("../../assets/people/women-79.jpg"),
} as const;
export type Person = keyof typeof PEOPLE;
/** The signed-in user (hallelx2) in the design. */
export const ME: Person = "men-32";
