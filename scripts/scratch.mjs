// Throwaway folders for the UI tests: GB_SCRATCH, or gitberserker-scratch in the system temp folder.
import { tmpdir } from "node:os";
import { join } from "node:path";

export const SCRATCH = process.env.GB_SCRATCH || join(tmpdir(), "gitberserker-scratch");
export const scratch = (...parts) => join(SCRATCH, ...parts);
