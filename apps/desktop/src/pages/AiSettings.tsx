import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { loadAiSettings, saveAiSettings, type AiSettings } from "../api";
import { clearChat } from "../chat";
import { tr } from "../language";

export function AiSettingsSection() {
  const settings = useQuery({ queryKey: ["ai-settings"], queryFn: loadAiSettings });
  return settings.data ? <AiForm key={settings.dataUpdatedAt} saved={settings.data} /> : null;
}

function AiForm({ saved }: { saved: AiSettings }) {
  const queryClient = useQueryClient();
  const [form, setForm] = useState({ ...saved, api_key: "" });
  const save = useMutation({
    mutationFn: () => {
      const { base_url, model, about, api_key } = form;
      return saveAiSettings({ base_url, model, about, ...(api_key ? { api_key } : {}) });
    },
    onSuccess: async () => {
      // 不同服务的聊天记录格式不通用。
      if (form.base_url !== saved.base_url || form.model !== saved.model) {
        clearChat();
      }
      await queryClient.invalidateQueries({ queryKey: ["ai-settings"] });
    },
  });
  const isChanged =
    form.api_key !== "" || form.base_url !== saved.base_url || form.model !== saved.model || form.about !== saved.about;
  const field = (key: "base_url" | "model" | "about" | "api_key") => ({
    value: form[key],
    onChange: (event: { target: { value: string } }) => setForm({ ...form, [key]: event.target.value }),
  });

  return (
    <form
      className="setting ai-form"
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate();
      }}
    >
      <label>
        {tr("Address", "地址")}
        <input spellCheck={false} {...field("base_url")} />
      </label>
      <label>
        API key
        <input
          type="password"
          autoComplete="off"
          placeholder={
            saved.has_key
              ? tr("Saved. Leave empty to keep it.", "已保存，不改就留空")
              : tr("Paste your key", "粘贴你的 key")
          }
          {...field("api_key")}
        />
      </label>
      <label>
        {tr("Model", "模型")}
        <input spellCheck={false} {...field("model")} />
      </label>
      <label>
        {tr("My PC", "我的情况")}
        <textarea
          rows={3}
          placeholder={tr(
            "For example: air cooler, prefer it quiet, up to 80°C under full load is fine",
            "例如：利民 PA120 风冷，更在意安静，满载 80°C 以内都能接受",
          )}
          {...field("about")}
        />
      </label>
      <div className="form-actions">
        <button type="submit" className="primary" disabled={!isChanged || save.isPending}>
          {tr("Save", "保存")}
        </button>
      </div>
      {save.isError && <p className="danger">{save.error.message}</p>}
    </form>
  );
}
