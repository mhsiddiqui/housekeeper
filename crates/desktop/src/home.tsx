import { createContext, useContext } from "react";
import { tilde } from "./environment";

/** The user's home folder, which paths are shown from as `~`; empty until the backend has said. */
export const HomeContext = createContext("");

/** A function that shows a path from `~` when it is in the home folder. */
export function useTilde(): (path: string) => string {
  const home = useContext(HomeContext);
  return (path) => (home ? tilde(path, home) : path);
}
