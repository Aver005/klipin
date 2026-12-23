/** «1 день», «2 дня», «5 дней» */
export const plural = (count: number, [one, few, many]: [string, string, string]) => {
  const form = new Intl.PluralRules("ru").select(count);
  return `${count} ${form === "one" ? one : form === "few" ? few : many}`;
};
