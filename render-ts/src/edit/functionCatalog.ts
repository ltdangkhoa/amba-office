/**
 * Every function the crate's formula evaluator computes (`src/evaluator*.rs`), with
 * its arguments and a one-line description in vi and en (other locales show en). A spec
 * (`functionCatalog.spec.ts`) reads the evaluator's source and fails when a function is added
 * there without an entry here.
 *
 * Argument spelling: `[name]` is optional, `name…` repeats.
 */
export interface FnEntry {
  name: string;
  args: string[];
  en: string;
  vi: string;
}

export interface FnArg {
  name: string;
  optional: boolean;
  repeat: boolean;
}

export const FUNCTION_CATALOG: FnEntry[] = [
  { name: "ABS", args: ["number"], en: "Absolute value of a number", vi: "Giá trị tuyệt đối của một số" },
  { name: "AND", args: ["logical1", "logical2…"], en: "TRUE when every condition is true", vi: "TRUE khi mọi điều kiện đều đúng" },
  { name: "AVERAGE", args: ["number1", "number2…"], en: "Average of numbers and ranges", vi: "Trung bình cộng của các số và vùng" },
  { name: "AVERAGEIF", args: ["range", "criteria", "[average_range]"], en: "Average of cells that meet a condition", vi: "Trung bình các ô thỏa một điều kiện" },
  { name: "AVERAGEIFS", args: ["average_range", "criteria_range1", "criteria1", "criteria_range2…", "criteria2…"], en: "Average of cells that meet several conditions", vi: "Trung bình các ô thỏa nhiều điều kiện" },
  { name: "AVG", args: ["number1", "number2…"], en: "Average of numbers and ranges (same as AVERAGE)", vi: "Trung bình cộng (như AVERAGE)" },
  { name: "CHAR", args: ["number"], en: "The character with a number from 1 to 255", vi: "Ký tự có mã số từ 1 đến 255" },
  { name: "CHOOSE", args: ["index_num", "value1", "value2…"], en: "One of the values, by its place in the list", vi: "Chọn một trong các giá trị theo vị trí" },
  { name: "CLEAN", args: ["text"], en: "Text without the characters that are not printed, such as line breaks", vi: "Chuỗi đã bỏ các ký tự không in được, như dấu xuống dòng" },
  { name: "CODE", args: ["text"], en: "Number of the first character of a text", vi: "Mã số của ký tự đầu tiên trong chuỗi" },
  { name: "COLUMNS", args: ["array"], en: "Number of columns of a range or array", vi: "Số cột của một vùng hoặc mảng" },
  { name: "CONCAT", args: ["text1", "text2…"], en: "Joins texts into one", vi: "Nối các chuỗi thành một" },
  { name: "CONCATENATE", args: ["text1", "text2…"], en: "Joins texts into one", vi: "Nối các chuỗi thành một" },
  { name: "COUNT", args: ["value1", "value2…"], en: "Counts the numbers", vi: "Đếm các ô chứa số" },
  { name: "COUNTA", args: ["value1", "value2…"], en: "Counts the cells that are not empty", vi: "Đếm các ô không trống" },
  { name: "COUNTBLANK", args: ["range"], en: "Counts the empty cells", vi: "Đếm các ô trống" },
  { name: "COUNTIF", args: ["range", "criteria"], en: "Counts cells that meet a condition", vi: "Đếm các ô thỏa một điều kiện" },
  { name: "COUNTIFS", args: ["criteria_range1", "criteria1", "criteria_range2…", "criteria2…"], en: "Counts cells that meet several conditions", vi: "Đếm các ô thỏa nhiều điều kiện" },
  { name: "DATE", args: ["year", "month", "day"], en: "A date from year, month and day", vi: "Tạo ngày từ năm, tháng và ngày" },
  { name: "DATEDIF", args: ["start_date", "end_date", "unit"], en: "Difference between two dates in D, M, Y, YM, MD or YD", vi: "Chênh lệch giữa hai ngày theo D, M, Y, YM, MD hoặc YD" },
  { name: "DAY", args: ["date"], en: "Day of the month of a date", vi: "Ngày trong tháng của một ngày" },
  { name: "DAYS", args: ["end_date", "start_date"], en: "Number of days between two dates", vi: "Số ngày giữa hai ngày" },
  { name: "EDATE", args: ["start_date", "months"], en: "The date some months before or after a date", vi: "Ngày sau (hoặc trước) một số tháng" },
  { name: "EOMONTH", args: ["start_date", "months"], en: "Last day of the month, some months away", vi: "Ngày cuối tháng, cách một số tháng" },
  { name: "EXACT", args: ["text1", "text2"], en: "TRUE when two texts are identical, upper and lower case included", vi: "TRUE khi hai chuỗi giống hệt nhau, phân biệt chữ hoa và chữ thường" },
  { name: "FILTER", args: ["array", "include", "[if_empty]"], en: "Keeps the rows (or columns) of a range that meet a condition; the result spills", vi: "Giữ các hàng (hoặc cột) của vùng thỏa điều kiện; kết quả tràn sang các ô bên cạnh" },
  { name: "FIND", args: ["find_text", "within_text", "[start_num]"], en: "Position of one text in another, upper and lower case matter", vi: "Vị trí của một chuỗi trong chuỗi khác, phân biệt chữ hoa và chữ thường" },
  { name: "HLOOKUP", args: ["lookup_value", "table_array", "row_index", "[range_lookup]"], en: "Looks a value up in the top row and returns a row below it", vi: "Tìm giá trị ở hàng trên cùng và trả về một hàng bên dưới" },
  { name: "IF", args: ["condition", "value_if_true", "[value_if_false]"], en: "One value when a condition is true, another when it is not", vi: "Một giá trị khi điều kiện đúng, giá trị khác khi sai" },
  { name: "IFERROR", args: ["value", "value_if_error"], en: "A fallback when a formula gives an error", vi: "Giá trị dự phòng khi công thức báo lỗi" },
  { name: "IFNA", args: ["value", "value_if_na"], en: "A fallback when a formula gives #N/A", vi: "Giá trị dự phòng khi công thức báo #N/A" },
  { name: "IFS", args: ["condition1", "value1", "condition2…", "value2…"], en: "The value of the first condition that is true", vi: "Giá trị ứng với điều kiện đúng đầu tiên" },
  { name: "INDEX", args: ["array", "row_num", "[column_num]"], en: "The value at a row and column of a range", vi: "Giá trị tại một hàng và cột của vùng" },
  { name: "INT", args: ["number"], en: "Rounds down to the nearest integer", vi: "Làm tròn xuống số nguyên gần nhất" },
  { name: "ISBLANK", args: ["value"], en: "TRUE when the cell is empty", vi: "TRUE khi ô trống" },
  { name: "ISERR", args: ["value"], en: "TRUE when the value is an error other than #N/A", vi: "TRUE khi giá trị là lỗi khác #N/A" },
  { name: "ISERROR", args: ["value"], en: "TRUE when the value is any error", vi: "TRUE khi giá trị là một lỗi bất kỳ" },
  { name: "ISLOGICAL", args: ["value"], en: "TRUE when the value is TRUE or FALSE", vi: "TRUE khi giá trị là TRUE hoặc FALSE" },
  { name: "ISNA", args: ["value"], en: "TRUE when the value is #N/A", vi: "TRUE khi giá trị là #N/A" },
  { name: "ISNONTEXT", args: ["value"], en: "TRUE when the value is not a text", vi: "TRUE khi giá trị không phải chuỗi" },
  { name: "ISNUMBER", args: ["value"], en: "TRUE when the value is a number", vi: "TRUE khi giá trị là số" },
  { name: "ISTEXT", args: ["value"], en: "TRUE when the value is a text", vi: "TRUE khi giá trị là chuỗi" },
  { name: "LEFT", args: ["text", "[num_chars]"], en: "The first characters of a text", vi: "Các ký tự đầu của chuỗi" },
  { name: "LEN", args: ["text"], en: "Number of characters in a text", vi: "Số ký tự của chuỗi" },
  { name: "LOWER", args: ["text"], en: "Text in lower case", vi: "Chuỗi viết thường" },
  { name: "MATCH", args: ["lookup_value", "lookup_array", "[match_type]"], en: "Position of a value in a range", vi: "Vị trí của một giá trị trong vùng" },
  { name: "MAX", args: ["number1", "number2…"], en: "The largest number", vi: "Số lớn nhất" },
  { name: "MAXIFS", args: ["max_range", "criteria_range1", "criteria1", "criteria_range2…", "criteria2…"], en: "The largest number among the cells that meet the conditions", vi: "Số lớn nhất trong các ô thỏa các điều kiện" },
  { name: "MID", args: ["text", "start_num", "num_chars"], en: "Characters from the middle of a text", vi: "Các ký tự ở giữa chuỗi" },
  { name: "MIN", args: ["number1", "number2…"], en: "The smallest number", vi: "Số nhỏ nhất" },
  { name: "MINIFS", args: ["min_range", "criteria_range1", "criteria1", "criteria_range2…", "criteria2…"], en: "The smallest number among the cells that meet the conditions", vi: "Số nhỏ nhất trong các ô thỏa các điều kiện" },
  { name: "MOD", args: ["number", "divisor"], en: "Remainder of a division", vi: "Số dư của phép chia" },
  { name: "MONTH", args: ["date"], en: "Month of a date (1-12)", vi: "Tháng của một ngày (1-12)" },
  { name: "N", args: ["value"], en: "A value as a number (TRUE is 1, a text is 0)", vi: "Giá trị dạng số (TRUE là 1, chuỗi là 0)" },
  { name: "NA", args: [], en: "The error #N/A: no value is available", vi: "Lỗi #N/A: không có giá trị" },
  { name: "NETWORKDAYS", args: ["start_date", "end_date", "[holidays]"], en: "Working days between two dates", vi: "Số ngày làm việc giữa hai ngày" },
  { name: "NOT", args: ["logical"], en: "Reverses TRUE and FALSE", vi: "Đảo ngược TRUE và FALSE" },
  { name: "OR", args: ["logical1", "logical2…"], en: "TRUE when any condition is true", vi: "TRUE khi có một điều kiện đúng" },
  { name: "POWER", args: ["number", "power"], en: "A number raised to a power", vi: "Lũy thừa của một số" },
  { name: "PRODUCT", args: ["number1", "number2…"], en: "Multiplies the numbers", vi: "Nhân các số với nhau" },
  { name: "PROPER", args: ["text"], en: "Text with the first letter of each word in upper case", vi: "Chuỗi viết hoa chữ cái đầu mỗi từ" },
  { name: "REPLACE", args: ["old_text", "start_num", "num_chars", "new_text"], en: "Puts another text in the place of some characters", vi: "Thay một số ký tự tại một vị trí bằng chuỗi khác" },
  { name: "REPT", args: ["text", "number_times"], en: "Repeats a text", vi: "Lặp lại một chuỗi nhiều lần" },
  { name: "RIGHT", args: ["text", "[num_chars]"], en: "The last characters of a text", vi: "Các ký tự cuối của chuỗi" },
  { name: "ROUND", args: ["number", "num_digits"], en: "Rounds to a number of digits", vi: "Làm tròn đến một số chữ số" },
  { name: "ROUNDDOWN", args: ["number", "num_digits"], en: "Rounds towards zero", vi: "Làm tròn xuống (về phía 0)" },
  { name: "ROUNDUP", args: ["number", "num_digits"], en: "Rounds away from zero", vi: "Làm tròn lên (xa số 0)" },
  { name: "ROWS", args: ["array"], en: "Number of rows of a range or array", vi: "Số dòng của một vùng hoặc mảng" },
  { name: "SEARCH", args: ["find_text", "within_text", "[start_num]"], en: "Position of one text in another, without regard to case; ? and * stand for any characters", vi: "Vị trí của một chuỗi trong chuỗi khác, không phân biệt hoa thường; ? và * thay cho ký tự bất kỳ" },
  { name: "SEQUENCE", args: ["rows", "[columns]", "[start]", "[step]"], en: "A list of numbers that spills into the cells below and to the right", vi: "Dãy số tràn xuống các ô bên dưới và sang phải" },
  { name: "SORT", args: ["array", "[sort_index]", "[sort_order]", "[by_col]"], en: "Sorts a range; the result spills", vi: "Sắp xếp một vùng; kết quả tràn sang các ô bên cạnh" },
  { name: "SORTBY", args: ["array", "by_array1", "[sort_order1]", "by_array2…", "sort_order2…"], en: "Sorts a range by the values of another range; the result spills", vi: "Sắp xếp một vùng theo giá trị của vùng khác; kết quả tràn sang các ô bên cạnh" },
  { name: "SQRT", args: ["number"], en: "Square root", vi: "Căn bậc hai" },
  { name: "SUBSTITUTE", args: ["text", "old_text", "new_text", "[instance_num]"], en: "Replaces a text wherever it is found, or one place of it", vi: "Thay một chuỗi con ở mọi chỗ, hoặc ở lần xuất hiện được chọn" },
  { name: "SUBTOTAL", args: ["function_num", "ref1", "ref2…"], en: "A total (1–11, e.g. 9 = SUM) of ranges, ignoring other subtotals and filtered rows; 101–111 also ignore hidden rows", vi: "Tổng con (1–11, vd 9 = SUM) của các vùng, bỏ qua tổng con khác và hàng bị lọc; 101–111 bỏ qua cả hàng ẩn" },
  { name: "SUM", args: ["number1", "number2…"], en: "Adds the numbers and ranges", vi: "Cộng các số và vùng" },
  { name: "SUMIF", args: ["range", "criteria", "[sum_range]"], en: "Adds cells that meet a condition", vi: "Cộng các ô thỏa một điều kiện" },
  { name: "SUMIFS", args: ["sum_range", "criteria_range1", "criteria1", "criteria_range2…", "criteria2…"], en: "Adds cells that meet several conditions", vi: "Cộng các ô thỏa nhiều điều kiện" },
  { name: "SUMPRODUCT", args: ["array1", "array2…"], en: "Multiplies ranges element by element and adds", vi: "Nhân các vùng từng phần tử rồi cộng lại" },
  { name: "SWITCH", args: ["expression", "value1", "result1", "value2…", "result2…", "[default]"], en: "The result of the first value that equals the expression", vi: "Kết quả ứng với giá trị đầu tiên bằng biểu thức" },
  { name: "TEXT", args: ["value", "format_text"], en: "A number as text in a format", vi: "Đổi số thành chuỗi theo một định dạng" },
  { name: "TEXTJOIN", args: ["delimiter", "ignore_empty", "text1", "text2…"], en: "Joins texts and ranges with a delimiter between them", vi: "Nối các chuỗi và vùng, có dấu phân cách ở giữa" },
  { name: "TRANSPOSE", args: ["array"], en: "Turns rows into columns and columns into rows; the result spills", vi: "Đổi hàng thành cột và cột thành hàng; kết quả tràn sang các ô bên cạnh" },
  { name: "TRIM", args: ["text"], en: "Removes extra spaces", vi: "Bỏ khoảng trắng thừa" },
  { name: "UNICHAR", args: ["number"], en: "The character with a Unicode number", vi: "Ký tự có mã Unicode cho trước" },
  { name: "UNICODE", args: ["text"], en: "Unicode number of the first character of a text", vi: "Mã Unicode của ký tự đầu tiên trong chuỗi" },
  { name: "UNIQUE", args: ["array", "[by_col]", "[exactly_once]"], en: "The distinct rows of a range; the result spills", vi: "Các hàng khác nhau của một vùng; kết quả tràn sang các ô bên cạnh" },
  { name: "UPPER", args: ["text"], en: "Text in upper case", vi: "Chuỗi viết hoa" },
  { name: "VALUE", args: ["text"], en: "A text as a number", vi: "Đổi chuỗi thành số" },
  { name: "VLOOKUP", args: ["lookup_value", "table_array", "col_index", "[range_lookup]"], en: "Looks a value up in the first column and returns a column to its right", vi: "Tìm giá trị ở cột đầu và trả về một cột bên phải" },
  { name: "WEEKDAY", args: ["date", "[return_type]"], en: "Day of the week of a date", vi: "Thứ trong tuần của một ngày" },
  { name: "WEEKNUM", args: ["date", "[return_type]"], en: "Week number of the year", vi: "Số tuần trong năm" },
  { name: "XLOOKUP", args: ["lookup_value", "lookup_array", "return_array", "[if_not_found]", "[match_mode]", "[search_mode]"], en: "Looks a value up in any range and returns the match from another", vi: "Tìm giá trị trong một vùng và trả về kết quả khớp từ vùng khác" },
  { name: "XMATCH", args: ["lookup_value", "lookup_array", "[match_mode]", "[search_mode]"], en: "Position of a value in a range", vi: "Vị trí của một giá trị trong vùng" },
  { name: "XOR", args: ["logical1", "logical2…"], en: "TRUE when an odd number of conditions are true", vi: "TRUE khi có một số lẻ điều kiện đúng" },
  { name: "YEAR", args: ["date"], en: "Year of a date", vi: "Năm của một ngày" },
];

/** An argument spelling cut into its name and flags. */
export function parseArg(spec: string): FnArg {
  const optional = spec.startsWith("[") && spec.endsWith("]");
  const bare = optional ? spec.slice(1, -1) : spec;
  const repeat = bare.endsWith("…");
  return { name: repeat ? bare.slice(0, -1) : bare, optional, repeat };
}

const BY_NAME = new Map(FUNCTION_CATALOG.map((f) => [f.name, f]));

export function findFunction(name: string): FnEntry | undefined {
  return BY_NAME.get(name.toUpperCase());
}

export function describeFunction(f: FnEntry, locale: string): string {
  return locale === "vi" ? f.vi : f.en;
}
