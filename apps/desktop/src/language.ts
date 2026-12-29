export type Language = "en" | "zh";

const STORAGE_KEY = "pcuc-language";

/** 默认英文。切换时会重新打开页面，所以运行期间不会变。 */
export const LANGUAGE: Language = localStorage.getItem(STORAGE_KEY) === "zh" ? "zh" : "en";

/** 两种语言写在一起，改文字时不会漏掉另一种。 */
export const tr = (english: string, chinese: string): string => (LANGUAGE === "zh" ? chinese : english);

/** 英文的数量要区分单复数；中文直接写在 `tr` 里。 */
export const plural = (count: number, singular: string, pluralForm = `${singular}s`): string =>
  `${count} ${count === 1 ? singular : pluralForm}`;

export const LIST_SEPARATOR = tr(", ", "、");
export const CLAUSE_SEPARATOR = tr(", ", "，");

export function setLanguage(language: Language) {
  localStorage.setItem(STORAGE_KEY, language);
  location.reload();
}
