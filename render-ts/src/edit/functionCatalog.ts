/**
 * Every function the crate's formula evaluator computes (`src/evaluator*.rs`), with
 * its arguments and a one-line description in vi and en (other locales show en). A spec
 * (`functionCatalog.spec.ts`) reads the evaluator's source and fails when a function is added
 * there without an entry here.
 *
 * `rank` puts the common functions first in the suggestions: 1 for those of everyday sheets, 2 for the
 * next, none for all others. Within a rank the order is that of this list, alphabetical.
 *
 * Argument spelling: `[name]` is optional, `name…` repeats.
 */
import { languageOf, type OfficeLocale } from "./numberLocale.js";
export interface FnEntry {
  name: string;
  rank?: number;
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
  { name: "ABS", rank: 2, args: ["number"], en: "Absolute value of a number", vi: "Giá trị tuyệt đối của một số" },
  { name: "AND", rank: 1, args: ["logical1", "logical2…"], en: "TRUE when every condition is true", vi: "TRUE khi mọi điều kiện đều đúng" },
  { name: "AVERAGE", rank: 1, args: ["number1", "number2…"], en: "Average of numbers and ranges", vi: "Trung bình cộng của các số và vùng" },
  { name: "AVERAGEIF", rank: 2, args: ["range", "criteria", "[average_range]"], en: "Average of cells that meet a condition", vi: "Trung bình các ô thỏa một điều kiện" },
  { name: "AVERAGEIFS", rank: 2, args: ["average_range", "criteria_range1", "criteria1", "criteria_range2…", "criteria2…"], en: "Average of cells that meet several conditions", vi: "Trung bình các ô thỏa nhiều điều kiện" },
  { name: "AVG", args: ["number1", "number2…"], en: "Average of numbers and ranges (same as AVERAGE)", vi: "Trung bình cộng (như AVERAGE)" },
  { name: "CEILING", args: ["number", "significance"], en: "Rounds up to a multiple of a number", vi: "Làm tròn lên bội số của một số" },
  { name: "CEILING.MATH", args: ["number", "[significance]", "[mode]"], en: "Rounds up to a multiple of a number; the mode says which way a negative number goes", vi: "Làm tròn lên bội số của một số; mode chọn chiều làm tròn số âm" },
  { name: "CHAR", args: ["number"], en: "The character with a number from 1 to 255", vi: "Ký tự có mã số từ 1 đến 255" },
  { name: "CHOOSE", args: ["index_num", "value1", "value2…"], en: "One of the values, by its place in the list", vi: "Chọn một trong các giá trị theo vị trí" },
  { name: "CLEAN", args: ["text"], en: "Text without the characters that are not printed, such as line breaks", vi: "Chuỗi đã bỏ các ký tự không in được, như dấu xuống dòng" },
  { name: "CODE", args: ["text"], en: "Number of the first character of a text", vi: "Mã số của ký tự đầu tiên trong chuỗi" },
  { name: "COLUMN", args: ["[reference]"], en: "Number of the column of a cell, or of the formula's own", vi: "Số thứ tự cột của một ô, hoặc của chính ô công thức" },
  { name: "COLUMNS", args: ["array"], en: "Number of columns of a range or array", vi: "Số cột của một vùng hoặc mảng" },
  { name: "CONCAT", rank: 1, args: ["text1", "text2…"], en: "Joins texts into one", vi: "Nối các chuỗi thành một" },
  { name: "CONCATENATE", rank: 2, args: ["text1", "text2…"], en: "Joins texts into one", vi: "Nối các chuỗi thành một" },
  { name: "COUNT", rank: 1, args: ["value1", "value2…"], en: "Counts the numbers", vi: "Đếm các ô chứa số" },
  { name: "COUNTA", rank: 1, args: ["value1", "value2…"], en: "Counts the cells that are not empty", vi: "Đếm các ô không trống" },
  { name: "COUNTBLANK", rank: 2, args: ["range"], en: "Counts the empty cells", vi: "Đếm các ô trống" },
  { name: "COUNTIF", rank: 1, args: ["range", "criteria"], en: "Counts cells that meet a condition", vi: "Đếm các ô thỏa một điều kiện" },
  { name: "COUNTIFS", rank: 1, args: ["criteria_range1", "criteria1", "criteria_range2…", "criteria2…"], en: "Counts cells that meet several conditions", vi: "Đếm các ô thỏa nhiều điều kiện" },
  { name: "DATE", rank: 1, args: ["year", "month", "day"], en: "A date from year, month and day", vi: "Tạo ngày từ năm, tháng và ngày" },
  { name: "DATEDIF", rank: 2, args: ["start_date", "end_date", "unit"], en: "Difference between two dates in D, M, Y, YM, MD or YD", vi: "Chênh lệch giữa hai ngày theo D, M, Y, YM, MD hoặc YD" },
  { name: "DAY", rank: 2, args: ["date"], en: "Day of the month of a date", vi: "Ngày trong tháng của một ngày" },
  { name: "DAYS", args: ["end_date", "start_date"], en: "Number of days between two dates", vi: "Số ngày giữa hai ngày" },
  { name: "DAYS360", args: ["start_date", "end_date", "[method]"], en: "Days between two dates in a year of 12 months of 30 days", vi: "Số ngày giữa hai ngày theo năm 360 ngày (12 tháng, mỗi tháng 30 ngày)" },
  { name: "EDATE", rank: 2, args: ["start_date", "months"], en: "The date some months before or after a date", vi: "Ngày sau (hoặc trước) một số tháng" },
  { name: "EOMONTH", rank: 2, args: ["start_date", "months"], en: "Last day of the month, some months away", vi: "Ngày cuối tháng, cách một số tháng" },
  { name: "EVEN", args: ["number"], en: "Rounds away from zero to an even number", vi: "Làm tròn ra xa số 0 đến số chẵn" },
  { name: "EXACT", args: ["text1", "text2"], en: "TRUE when two texts are identical, upper and lower case included", vi: "TRUE khi hai chuỗi giống hệt nhau, phân biệt chữ hoa và chữ thường" },
  { name: "EXP", args: ["number"], en: "The number e raised to a power", vi: "Lũy thừa của số e" },
  { name: "FILTER", rank: 2, args: ["array", "include", "[if_empty]"], en: "Keeps the rows (or columns) of a range that meet a condition; the result spills", vi: "Giữ các hàng (hoặc cột) của vùng thỏa điều kiện; kết quả tràn sang các ô bên cạnh" },
  { name: "FIND", args: ["find_text", "within_text", "[start_num]"], en: "Position of one text in another, upper and lower case matter", vi: "Vị trí của một chuỗi trong chuỗi khác, phân biệt chữ hoa và chữ thường" },
  { name: "FLOOR", args: ["number", "significance"], en: "Rounds down to a multiple of a number", vi: "Làm tròn xuống bội số của một số" },
  { name: "FLOOR.MATH", args: ["number", "[significance]", "[mode]"], en: "Rounds down to a multiple of a number; the mode says which way a negative number goes", vi: "Làm tròn xuống bội số của một số; mode chọn chiều làm tròn số âm" },
  { name: "FV", args: ["rate", "nper", "pmt", "[pv]", "[type]"], en: "What equal payments grow to at a fixed rate", vi: "Giá trị tương lai của các khoản trả đều với lãi suất cố định" },
  { name: "HLOOKUP", rank: 2, args: ["lookup_value", "table_array", "row_index", "[range_lookup]"], en: "Looks a value up in the top row and returns a row below it", vi: "Tìm giá trị ở hàng trên cùng và trả về một hàng bên dưới" },
  { name: "HOUR", args: ["time"], en: "Hour of a time (0-23)", vi: "Giờ của một thời điểm (0-23)" },
  { name: "IF", rank: 1, args: ["condition", "value_if_true", "[value_if_false]"], en: "One value when a condition is true, another when it is not", vi: "Một giá trị khi điều kiện đúng, giá trị khác khi sai" },
  { name: "IFERROR", rank: 1, args: ["value", "value_if_error"], en: "A fallback when a formula gives an error", vi: "Giá trị dự phòng khi công thức báo lỗi" },
  { name: "IFNA", rank: 2, args: ["value", "value_if_na"], en: "A fallback when a formula gives #N/A", vi: "Giá trị dự phòng khi công thức báo #N/A" },
  { name: "IFS", rank: 2, args: ["condition1", "value1", "condition2…", "value2…"], en: "The value of the first condition that is true", vi: "Giá trị ứng với điều kiện đúng đầu tiên" },
  { name: "INDEX", rank: 1, args: ["array", "row_num", "[column_num]"], en: "The value at a row and column of a range", vi: "Giá trị tại một hàng và cột của vùng" },
  { name: "INT", rank: 2, args: ["number"], en: "Rounds down to the nearest integer", vi: "Làm tròn xuống số nguyên gần nhất" },
  { name: "IPMT", args: ["rate", "per", "nper", "pv", "[fv]", "[type]"], en: "The interest in one payment of a loan", vi: "Phần lãi trong một kỳ trả của khoản vay" },
  { name: "IRR", args: ["values", "[guess]"], en: "The rate at which payments out and in balance, one per period", vi: "Tỷ suất hoàn vốn nội bộ của dòng tiền, mỗi kỳ một khoản" },
  { name: "ISBLANK", rank: 2, args: ["value"], en: "TRUE when the cell is empty", vi: "TRUE khi ô trống" },
  { name: "ISERR", args: ["value"], en: "TRUE when the value is an error other than #N/A", vi: "TRUE khi giá trị là lỗi khác #N/A" },
  { name: "ISERROR", rank: 2, args: ["value"], en: "TRUE when the value is any error", vi: "TRUE khi giá trị là một lỗi bất kỳ" },
  { name: "ISEVEN", args: ["number"], en: "TRUE when the number is even", vi: "TRUE khi số là số chẵn" },
  { name: "ISLOGICAL", args: ["value"], en: "TRUE when the value is TRUE or FALSE", vi: "TRUE khi giá trị là TRUE hoặc FALSE" },
  { name: "ISNA", args: ["value"], en: "TRUE when the value is #N/A", vi: "TRUE khi giá trị là #N/A" },
  { name: "ISNONTEXT", args: ["value"], en: "TRUE when the value is not a text", vi: "TRUE khi giá trị không phải chuỗi" },
  { name: "ISNUMBER", rank: 2, args: ["value"], en: "TRUE when the value is a number", vi: "TRUE khi giá trị là số" },
  { name: "ISODD", args: ["number"], en: "TRUE when the number is odd", vi: "TRUE khi số là số lẻ" },
  { name: "ISOWEEKNUM", args: ["date"], en: "Number of the week in the year by ISO 8601", vi: "Số thứ tự tuần trong năm theo ISO 8601" },
  { name: "ISTEXT", args: ["value"], en: "TRUE when the value is a text", vi: "TRUE khi giá trị là chuỗi" },
  { name: "LARGE", rank: 2, args: ["array", "k"], en: "The k-th largest number of a range", vi: "Số lớn thứ k trong vùng" },
  { name: "LEFT", rank: 1, args: ["text", "[num_chars]"], en: "The first characters of a text", vi: "Các ký tự đầu của chuỗi" },
  { name: "LEN", rank: 2, args: ["text"], en: "Number of characters in a text", vi: "Số ký tự của chuỗi" },
  { name: "LN", args: ["number"], en: "Natural logarithm of a number", vi: "Logarit tự nhiên của một số" },
  { name: "LOG", args: ["number", "[base]"], en: "Logarithm of a number, to base 10 unless another is given", vi: "Logarit của một số, cơ số 10 nếu không ghi" },
  { name: "LOG10", args: ["number"], en: "Logarithm of a number to base 10", vi: "Logarit cơ số 10 của một số" },
  { name: "LOOKUP", args: ["lookup_value", "lookup_vector", "[result_vector]"], en: "Looks a value up in a sorted row or column and returns the value beside it", vi: "Tìm giá trị trong một hàng hoặc cột đã sắp xếp và trả về giá trị tương ứng" },
  { name: "LOWER", rank: 2, args: ["text"], en: "Text in lower case", vi: "Chuỗi viết thường" },
  { name: "MATCH", rank: 1, args: ["lookup_value", "lookup_array", "[match_type]"], en: "Position of a value in a range", vi: "Vị trí của một giá trị trong vùng" },
  { name: "MAX", rank: 1, args: ["number1", "number2…"], en: "The largest number", vi: "Số lớn nhất" },
  { name: "MAXIFS", args: ["max_range", "criteria_range1", "criteria1", "criteria_range2…", "criteria2…"], en: "The largest number among the cells that meet the conditions", vi: "Số lớn nhất trong các ô thỏa các điều kiện" },
  { name: "MEDIAN", rank: 2, args: ["number1", "number2…"], en: "The number in the middle of the numbers", vi: "Số trung vị của các số" },
  { name: "MID", rank: 1, args: ["text", "start_num", "num_chars"], en: "Characters from the middle of a text", vi: "Các ký tự ở giữa chuỗi" },
  { name: "MIN", rank: 1, args: ["number1", "number2…"], en: "The smallest number", vi: "Số nhỏ nhất" },
  { name: "MINIFS", args: ["min_range", "criteria_range1", "criteria1", "criteria_range2…", "criteria2…"], en: "The smallest number among the cells that meet the conditions", vi: "Số nhỏ nhất trong các ô thỏa các điều kiện" },
  { name: "MINUTE", args: ["time"], en: "Minute of a time (0-59)", vi: "Phút của một thời điểm (0-59)" },
  { name: "MOD", rank: 2, args: ["number", "divisor"], en: "Remainder of a division", vi: "Số dư của phép chia" },
  { name: "MONTH", rank: 2, args: ["date"], en: "Month of a date (1-12)", vi: "Tháng của một ngày (1-12)" },
  { name: "MROUND", args: ["number", "multiple"], en: "Rounds to the nearest multiple of a number", vi: "Làm tròn đến bội số gần nhất của một số" },
  { name: "N", args: ["value"], en: "A value as a number (TRUE is 1, a text is 0)", vi: "Giá trị dạng số (TRUE là 1, chuỗi là 0)" },
  { name: "NA", args: [], en: "The error #N/A: no value is available", vi: "Lỗi #N/A: không có giá trị" },
  { name: "NETWORKDAYS", rank: 2, args: ["start_date", "end_date", "[holidays]"], en: "Working days between two dates", vi: "Số ngày làm việc giữa hai ngày" },
  { name: "NETWORKDAYS.INTL", args: ["start_date", "end_date", "[weekend]", "[holidays]"], en: "Working days between two dates, with the days of the weekend chosen", vi: "Số ngày làm việc giữa hai ngày, tự chọn ngày nghỉ cuối tuần" },
  { name: "NOT", rank: 2, args: ["logical"], en: "Reverses TRUE and FALSE", vi: "Đảo ngược TRUE và FALSE" },
  { name: "NOW", args: [], en: "The date and time of now", vi: "Ngày và giờ hiện tại" },
  { name: "NPER", args: ["rate", "pmt", "pv", "[fv]", "[type]"], en: "Number of periods until a loan is paid off", vi: "Số kỳ cần để trả hết khoản vay" },
  { name: "NPV", args: ["rate", "value1", "value2…"], en: "Present value of payments at the end of each period", vi: "Giá trị hiện tại ròng của dòng tiền ở cuối mỗi kỳ" },
  { name: "ODD", args: ["number"], en: "Rounds away from zero to an odd number", vi: "Làm tròn ra xa số 0 đến số lẻ" },
  { name: "OR", rank: 1, args: ["logical1", "logical2…"], en: "TRUE when any condition is true", vi: "TRUE khi có một điều kiện đúng" },
  { name: "PERCENTILE", args: ["array", "k"], en: "The value below which a part of the numbers lies, k from 0 to 1", vi: "Phân vị thứ k của các số, k từ 0 đến 1" },
  { name: "PERCENTILE.EXC", args: ["array", "k"], en: "The value below which a part of the numbers lies, without 0 and 1 for k", vi: "Phân vị thứ k của các số, k không gồm 0 và 1" },
  { name: "PERCENTILE.INC", args: ["array", "k"], en: "The value below which a part of the numbers lies, k from 0 to 1", vi: "Phân vị thứ k của các số, k từ 0 đến 1" },
  { name: "PI", args: [], en: "The number π, 3.14159265358979", vi: "Số π, 3.14159265358979" },
  { name: "PMT", rank: 2, args: ["rate", "nper", "pv", "[fv]", "[type]"], en: "The payment for each period of a loan", vi: "Số tiền trả mỗi kỳ của khoản vay" },
  { name: "POWER", args: ["number", "power"], en: "A number raised to a power", vi: "Lũy thừa của một số" },
  { name: "PPMT", args: ["rate", "per", "nper", "pv", "[fv]", "[type]"], en: "The part of one payment that pays the loan off", vi: "Phần gốc trong một kỳ trả của khoản vay" },
  { name: "PRODUCT", args: ["number1", "number2…"], en: "Multiplies the numbers", vi: "Nhân các số với nhau" },
  { name: "PROPER", args: ["text"], en: "Text with the first letter of each word in upper case", vi: "Chuỗi viết hoa chữ cái đầu mỗi từ" },
  { name: "PV", args: ["rate", "nper", "pmt", "[fv]", "[type]"], en: "What future payments are worth now", vi: "Giá trị hiện tại của các khoản trả sau này" },
  { name: "QUARTILE", args: ["array", "quart"], en: "A quartile of the numbers, quart from 0 to 4", vi: "Tứ phân vị của các số, quart từ 0 đến 4" },
  { name: "QUARTILE.EXC", args: ["array", "quart"], en: "A quartile of the numbers, quart from 1 to 3", vi: "Tứ phân vị của các số, quart từ 1 đến 3" },
  { name: "QUARTILE.INC", args: ["array", "quart"], en: "A quartile of the numbers, quart from 0 to 4", vi: "Tứ phân vị của các số, quart từ 0 đến 4" },
  { name: "QUOTIENT", args: ["numerator", "denominator"], en: "The whole part of a division", vi: "Phần nguyên của phép chia" },
  { name: "RANK", rank: 2, args: ["number", "ref", "[order]"], en: "Place of a number in a list, from the largest unless order is given", vi: "Thứ hạng của một số trong danh sách, từ lớn nhất nếu không ghi order" },
  { name: "RANK.AVG", args: ["number", "ref", "[order]"], en: "Place of a number in a list; equal numbers get the average place", vi: "Thứ hạng của một số trong danh sách; các số bằng nhau nhận hạng trung bình" },
  { name: "RANK.EQ", args: ["number", "ref", "[order]"], en: "Place of a number in a list; equal numbers get the best place", vi: "Thứ hạng của một số trong danh sách; các số bằng nhau nhận hạng cao nhất" },
  { name: "REPLACE", args: ["old_text", "start_num", "num_chars", "new_text"], en: "Puts another text in the place of some characters", vi: "Thay một số ký tự tại một vị trí bằng chuỗi khác" },
  { name: "REPT", args: ["text", "number_times"], en: "Repeats a text", vi: "Lặp lại một chuỗi nhiều lần" },
  { name: "RIGHT", rank: 1, args: ["text", "[num_chars]"], en: "The last characters of a text", vi: "Các ký tự cuối của chuỗi" },
  { name: "ROUND", rank: 1, args: ["number", "num_digits"], en: "Rounds to a number of digits", vi: "Làm tròn đến một số chữ số" },
  { name: "ROUNDDOWN", rank: 2, args: ["number", "num_digits"], en: "Rounds towards zero", vi: "Làm tròn xuống (về phía 0)" },
  { name: "ROUNDUP", rank: 2, args: ["number", "num_digits"], en: "Rounds away from zero", vi: "Làm tròn lên (xa số 0)" },
  { name: "ROW", rank: 2, args: ["[reference]"], en: "Number of the row of a cell, or of the formula's own", vi: "Số thứ tự hàng của một ô, hoặc của chính ô công thức" },
  { name: "ROWS", args: ["array"], en: "Number of rows of a range or array", vi: "Số dòng của một vùng hoặc mảng" },
  { name: "SEARCH", args: ["find_text", "within_text", "[start_num]"], en: "Position of one text in another, without regard to case; ? and * stand for any characters", vi: "Vị trí của một chuỗi trong chuỗi khác, không phân biệt hoa thường; ? và * thay cho ký tự bất kỳ" },
  { name: "SECOND", args: ["time"], en: "Second of a time (0-59)", vi: "Giây của một thời điểm (0-59)" },
  { name: "SEQUENCE", args: ["rows", "[columns]", "[start]", "[step]"], en: "A list of numbers that spills into the cells below and to the right", vi: "Dãy số tràn xuống các ô bên dưới và sang phải" },
  { name: "SIGN", args: ["number"], en: "1 for a number above zero, -1 below zero, 0 for zero", vi: "1 khi số dương, -1 khi số âm, 0 khi bằng 0" },
  { name: "SLN", args: ["cost", "salvage", "life"], en: "Depreciation for one period, the same for each", vi: "Khấu hao mỗi kỳ theo đường thẳng" },
  { name: "SMALL", rank: 2, args: ["array", "k"], en: "The k-th smallest number of a range", vi: "Số nhỏ thứ k trong vùng" },
  { name: "SORT", rank: 2, args: ["array", "[sort_index]", "[sort_order]", "[by_col]"], en: "Sorts a range; the result spills", vi: "Sắp xếp một vùng; kết quả tràn sang các ô bên cạnh" },
  { name: "SORTBY", args: ["array", "by_array1", "[sort_order1]", "by_array2…", "sort_order2…"], en: "Sorts a range by the values of another range; the result spills", vi: "Sắp xếp một vùng theo giá trị của vùng khác; kết quả tràn sang các ô bên cạnh" },
  { name: "SQRT", args: ["number"], en: "Square root", vi: "Căn bậc hai" },
  { name: "STDEV", args: ["number1", "number2…"], en: "Standard deviation of a sample", vi: "Độ lệch chuẩn của mẫu" },
  { name: "STDEV.P", args: ["number1", "number2…"], en: "Standard deviation of a whole population", vi: "Độ lệch chuẩn của toàn bộ tập hợp" },
  { name: "STDEV.S", args: ["number1", "number2…"], en: "Standard deviation of a sample", vi: "Độ lệch chuẩn của mẫu" },
  { name: "SUBSTITUTE", rank: 2, args: ["text", "old_text", "new_text", "[instance_num]"], en: "Replaces a text wherever it is found, or one place of it", vi: "Thay một chuỗi con ở mọi chỗ, hoặc ở lần xuất hiện được chọn" },
  { name: "SUBTOTAL", rank: 1, args: ["function_num", "ref1", "ref2…"], en: "A total (1–11, e.g. 9 = SUM) of ranges, ignoring other subtotals and filtered rows; 101–111 also ignore hidden rows", vi: "Tổng con (1–11, vd 9 = SUM) của các vùng, bỏ qua tổng con khác và hàng bị lọc; 101–111 bỏ qua cả hàng ẩn" },
  { name: "SUM", rank: 1, args: ["number1", "number2…"], en: "Adds the numbers and ranges", vi: "Cộng các số và vùng" },
  { name: "SUMIF", rank: 1, args: ["range", "criteria", "[sum_range]"], en: "Adds cells that meet a condition", vi: "Cộng các ô thỏa một điều kiện" },
  { name: "SUMIFS", rank: 1, args: ["sum_range", "criteria_range1", "criteria1", "criteria_range2…", "criteria2…"], en: "Adds cells that meet several conditions", vi: "Cộng các ô thỏa nhiều điều kiện" },
  { name: "SUMPRODUCT", rank: 1, args: ["array1", "array2…"], en: "Multiplies ranges element by element and adds", vi: "Nhân các vùng từng phần tử rồi cộng lại" },
  { name: "SUMSQ", args: ["number1", "number2…"], en: "Sum of the squares of the numbers", vi: "Tổng bình phương của các số" },
  { name: "SWITCH", args: ["expression", "value1", "result1", "value2…", "result2…", "[default]"], en: "The result of the first value that equals the expression", vi: "Kết quả ứng với giá trị đầu tiên bằng biểu thức" },
  { name: "TEXT", rank: 1, args: ["value", "format_text"], en: "A number as text in a format", vi: "Đổi số thành chuỗi theo một định dạng" },
  { name: "TEXTJOIN", rank: 2, args: ["delimiter", "ignore_empty", "text1", "text2…"], en: "Joins texts and ranges with a delimiter between them", vi: "Nối các chuỗi và vùng, có dấu phân cách ở giữa" },
  { name: "TIME", args: ["hour", "minute", "second"], en: "A time from hour, minute and second", vi: "Tạo thời điểm từ giờ, phút và giây" },
  { name: "TODAY", args: [], en: "Today's date", vi: "Ngày hôm nay" },
  { name: "TRANSPOSE", args: ["array"], en: "Turns rows into columns and columns into rows; the result spills", vi: "Đổi hàng thành cột và cột thành hàng; kết quả tràn sang các ô bên cạnh" },
  { name: "TRIM", rank: 1, args: ["text"], en: "Removes extra spaces", vi: "Bỏ khoảng trắng thừa" },
  { name: "TRUNC", args: ["number", "[num_digits]"], en: "Cuts a number off after some decimals", vi: "Cắt bỏ phần thập phân của số, giữ lại một số chữ số" },
  { name: "UNICHAR", args: ["number"], en: "The character with a Unicode number", vi: "Ký tự có mã Unicode cho trước" },
  { name: "UNICODE", args: ["text"], en: "Unicode number of the first character of a text", vi: "Mã Unicode của ký tự đầu tiên trong chuỗi" },
  { name: "UNIQUE", rank: 2, args: ["array", "[by_col]", "[exactly_once]"], en: "The distinct rows of a range; the result spills", vi: "Các hàng khác nhau của một vùng; kết quả tràn sang các ô bên cạnh" },
  { name: "UPPER", rank: 2, args: ["text"], en: "Text in upper case", vi: "Chuỗi viết hoa" },
  { name: "VALUE", rank: 2, args: ["text"], en: "A text as a number", vi: "Đổi chuỗi thành số" },
  { name: "VAR", args: ["number1", "number2…"], en: "Variance of a sample", vi: "Phương sai của mẫu" },
  { name: "VAR.P", args: ["number1", "number2…"], en: "Variance of a whole population", vi: "Phương sai của toàn bộ tập hợp" },
  { name: "VAR.S", args: ["number1", "number2…"], en: "Variance of a sample", vi: "Phương sai của mẫu" },
  { name: "VLOOKUP", rank: 1, args: ["lookup_value", "table_array", "col_index", "[range_lookup]"], en: "Looks a value up in the first column and returns a column to its right", vi: "Tìm giá trị ở cột đầu và trả về một cột bên phải" },
  { name: "WEEKDAY", rank: 2, args: ["date", "[return_type]"], en: "Day of the week of a date", vi: "Thứ trong tuần của một ngày" },
  { name: "WEEKNUM", args: ["date", "[return_type]"], en: "Week number of the year", vi: "Số tuần trong năm" },
  { name: "WORKDAY", rank: 2, args: ["start_date", "days", "[holidays]"], en: "The date some working days before or after a date", vi: "Ngày sau (hoặc trước) một số ngày làm việc" },
  { name: "WORKDAY.INTL", args: ["start_date", "days", "[weekend]", "[holidays]"], en: "The date some working days away, with the days of the weekend chosen", vi: "Ngày cách một số ngày làm việc, tự chọn ngày nghỉ cuối tuần" },
  { name: "XLOOKUP", rank: 1, args: ["lookup_value", "lookup_array", "return_array", "[if_not_found]", "[match_mode]", "[search_mode]"], en: "Looks a value up in any range and returns the match from another", vi: "Tìm giá trị trong một vùng và trả về kết quả khớp từ vùng khác" },
  { name: "XMATCH", args: ["lookup_value", "lookup_array", "[match_mode]", "[search_mode]"], en: "Position of a value in a range", vi: "Vị trí của một giá trị trong vùng" },
  { name: "XOR", args: ["logical1", "logical2…"], en: "TRUE when an odd number of conditions are true", vi: "TRUE khi có một số lẻ điều kiện đúng" },
  { name: "YEAR", rank: 2, args: ["date"], en: "Year of a date", vi: "Năm của một ngày" },
  { name: "YEARFRAC", args: ["start_date", "end_date", "[basis]"], en: "Part of a year between two dates", vi: "Phần của năm giữa hai ngày" },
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

export function describeFunction(f: FnEntry, locale: OfficeLocale): string {
  return languageOf(locale) === "vi" ? f.vi : f.en;
}
