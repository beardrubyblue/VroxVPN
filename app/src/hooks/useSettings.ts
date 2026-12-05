import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";

export function useSettings() {
  const [killSwitch, setKillSwitch] = useState(false);

  async function onKillSwitchChange(checked: boolean) {
    setKillSwitch(checked);
    await invoke("set_setting", { key: "kill_switch_enabled", value: checked });
  }

  return {
    killSwitch,
    setKillSwitch,
    onKillSwitchChange,
  };
}
