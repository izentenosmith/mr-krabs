import { api } from "@mr-krabs/api-client";

import { importsKey } from "../queries";

export const workbookQuery = (id: string) => ({ queryKey: [...importsKey, "workbook", id] as const, queryFn: () => api.importWorkbook.get(id) });
