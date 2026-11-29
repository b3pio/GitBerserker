import { useEffect, useState } from "react";

/** True once `flag` has stayed true for `ms`, so a quick refresh does not flash a spinner. */
export function useSlow(flag: boolean, ms = 400) {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    if (!flag) {
      setSlow(false);
      return;
    }
    const t = setTimeout(() => setSlow(true), ms);
    return () => clearTimeout(t);
  }, [flag, ms]);
  return slow;
}
