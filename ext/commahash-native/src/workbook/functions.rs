//! The functions formulas can use, for the list that opens while one is typed.

use std::collections::HashMap;

/// Arguments, and the functions that take them. Those in brackets can be left out.
const ARGUMENTS: &str = "\
: FALSE NA NOW PI RAND SHEETS TODAY TRUE
number: ABS ACOS ACOSH ACOT ACOTH ASIN ASINH ATAN ATANH COS COSH COT COTH CSC CSCH EVEN EXP FACT FACTDOUBLE GAMMA GAMMALN GAMMALN.PRECISE INT ISEVEN ISODD LN LOG10 ODD SEC SECH SIGN SIN SINH SQRT SQRTPI TAN TANH UNICHAR CHAR
number1, [number2], …: AVEDEV AVERAGE DEVSQ GEOMEAN HARMEAN KURT MAX MEDIAN MIN MODE MODE.MULT MODE.SNGL PRODUCT SKEW SKEW.P STDEV STDEV.P STDEV.S STDEVP SUM SUMSQ VAR VAR.P VAR.S VARP GCD LCM MULTINOMIAL
value1, [value2], …: AVERAGEA COUNT COUNTA MAXA MINA STDEVA STDEVPA VARA VARPA
logical1, [logical2], …: AND OR XOR
logical: NOT
value: ERROR.TYPE ISBLANK ISERR ISERROR ISLOGICAL ISNA ISNONTEXT ISNUMBER ISREF ISTEXT N T TYPE
argument: ISOMITTED
reference: AREAS FORMULATEXT ISFORMULA
[reference]: COLUMN ROW
array: COLUMNS ROWS MDETERM MINVERSE TRANSPOSE
array1, array2: MMULT
range: COUNTBLANK
[value]: SHEET
text: ASC CLEAN CODE ENCODEURL LEN LENB LOWER PROPER TRIM UNICODE UPPER VALUE
text1, [text2], …: CONCAT CONCATENATE
text1, text2: EXACT
condition, value_if_true, [value_if_false]: IF
value, value_if_error: IFERROR
value, value_if_na: IFNA
condition1, value1, [condition2, value2], …: IFS
[parameter1, parameter2, …], calculation: LAMBDA
name1, value1, [name2, value2], …, calculation: LET
expression, value1, result1, [default_or_value2, result2], …: SWITCH
array, lambda: BYCOL BYROW
array1, [array2], …, lambda: MAP
[initial_value], array, lambda: REDUCE SCAN
rows, columns, lambda: MAKEARRAY
x, y: ATAN2
index, value1, [value2], …: CHOOSE
number, [base]: LOG
number, power: POWER
bottom, top: RANDBETWEEN
number, digits: ROUND ROUNDDOWN ROUNDUP
number, [digits]: TRUNC
range, criterion, [sum_range]: SUMIF
range, criterion, [average_range]: AVERAGEIF
range, criterion: COUNTIF
sum_range, range1, criterion1, [range2, criterion2], …: SUMIFS
average_range, range1, criterion1, [range2, criterion2], …: AVERAGEIFS
max_range, range1, criterion1, [range2, criterion2], …: MAXIFS
min_range, range1, criterion1, [range2, criterion2], …: MINIFS
range1, criterion1, [range2, criterion2], …: COUNTIFS
array_x, array_y: SUMX2MY2 SUMX2PY2 SUMXMY2
array1, [array2], …: SUMPRODUCT
angle: RADIANS DEGREES
number, significance: CEILING FLOOR
number, [significance]: CEILING.PRECISE FLOOR.PRECISE ISO.CEILING ECMA.CEILING
number, [significance], [mode]: CEILING.MATH FLOOR.MATH
number, divisor: MOD
numerator, denominator: QUOTIENT
number, multiple: MROUND
number, radix, [min_length]: BASE
text, radix: DECIMAL
number, [form]: ROMAN
text: ARABIC
number, number_chosen: COMBIN COMBINA PERMUT PERMUTATIONA
dimension: MUNIT
x, n, m, coefficients: SERIESSUM
subset, all: PERCENTOF
info_type, [reference]: CELL
type_text: INFO
row, column, [absolute], [a1], [sheet]: ADDRESS
array, column1, [column2], …: CHOOSECOLS
array, row1, [row2], …: CHOOSEROWS
array, rows, [columns], [pad_with]: EXPAND
array, include, [if_empty]: FILTER
value, table, row_number, [approximate]: HLOOKUP
array1, [array2], …: HSTACK VSTACK
address, [text]: HYPERLINK
array, row, [column]: INDEX
text, [a1]: INDIRECT
value, lookup_range, [result_range]: LOOKUP
value, lookup_range, [match_type]: MATCH
reference, rows, columns, [height], [width]: OFFSET
array, [by_index], [order], [by_column]: SORT
array, by_array1, [order1], …: SORTBY
array, [by_column], [exactly_once]: UNIQUE
value, table, column_number, [approximate]: VLOOKUP
vector, count, [pad_with]: WRAPCOLS WRAPROWS
value, lookup_range, result_range, [if_not_found], [match_mode], [search_mode]: XLOOKUP
value, lookup_range, [match_mode], [search_mode]: XMATCH
range, [trim_rows], [trim_columns]: TRIMRANGE
array, rows, [columns]: TAKE DROP
array, [ignore], [by_column]: TOCOL TOROW
rows, [columns], [start], [step]: SEQUENCE
[rows], [columns], [min], [max], [whole_number]: RANDARRAY
text, column_delimiter, [row_delimiter], [ignore_empty], [match_mode], [pad_with]: TEXTSPLIT
find_text, within_text, [start]: FIND FINDB SEARCH SEARCHB
text, [count]: LEFT LEFTB RIGHT RIGHTB
text, start, count: MID MIDB
text, times: REPT
text, old_text, new_text, [which]: SUBSTITUTE
text, start, count, new_text: REPLACE REPLACEB
text, pattern, [return_mode], [ignore_case]: REGEXEXTRACT
text, pattern, replacement, [which], [ignore_case]: REGEXREPLACE
text, pattern, [ignore_case]: REGEXTEST
value, format: TEXT
text, delimiter, [which], [match_mode], [match_end], [if_not_found]: TEXTAFTER TEXTBEFORE
delimiter, ignore_empty, text1, [text2], …: TEXTJOIN
value, [format]: ARRAYTOTEXT VALUETOTEXT
number, [decimals]: DOLLAR
number, [decimals], [no_commas]: FIXED
text, [decimal_separator], [group_separator]: NUMBERVALUE
x, alpha, beta, cumulative, [low], [high]: BETA.DIST
x, alpha, beta, [low], [high]: BETADIST
probability, alpha, beta, [low], [high]: BETA.INV BETAINV
successes, trials, probability, cumulative: BINOM.DIST BINOMDIST
trials, probability, successes, [successes2]: BINOM.DIST.RANGE
trials, probability, alpha: BINOM.INV CRITBINOM
x, degrees, cumulative: CHISQ.DIST T.DIST
x, degrees: CHISQ.DIST.RT CHIDIST T.DIST.2T T.DIST.RT
probability, degrees: CHISQ.INV CHISQ.INV.RT CHIINV T.INV T.INV.2T TINV
actual_range, expected_range: CHISQ.TEST CHITEST
alpha, deviation, size: CONFIDENCE CONFIDENCE.NORM CONFIDENCE.T
array1, array2: COVAR COVARIANCE.P COVARIANCE.S CORREL PEARSON F.TEST FTEST
x, lambda, cumulative: EXPON.DIST EXPONDIST
x, degrees1, degrees2, cumulative: F.DIST
x, degrees1, degrees2: F.DIST.RT FDIST
probability, degrees1, degrees2: F.INV F.INV.RT FINV
x: FISHER GAUSS PHI ERF.PRECISE ERFC ERFC.PRECISE
y: FISHERINV
x, alpha, beta, cumulative: GAMMA.DIST GAMMADIST WEIBULL WEIBULL.DIST
probability, alpha, beta: GAMMA.INV GAMMAINV
sample_successes, sample_size, successes, size, cumulative: HYPGEOM.DIST
sample_successes, sample_size, successes, size: HYPGEOMDIST
array, k: LARGE SMALL PERCENTILE PERCENTILE.EXC PERCENTILE.INC
x, mean, deviation, cumulative: LOGNORM.DIST NORM.DIST NORMDIST
x, mean, deviation: LOGNORMDIST STANDARDIZE
probability, mean, deviation: LOGNORM.INV LOGINV NORM.INV NORMINV
failures, successes, probability, cumulative: NEGBINOM.DIST
failures, successes, probability: NEGBINOMDIST
z, cumulative: NORM.S.DIST
z: NORMSDIST
probability: NORM.S.INV NORMSINV
x, mean, cumulative: POISSON POISSON.DIST
number, range, [ascending]: RANK RANK.AVG RANK.EQ
x, degrees, tails: TDIST
array1, array2, tails, type: T.TEST TTEST
array, x, [deviation]: Z.TEST ZTEST
array, x, [digits]: PERCENTRANK PERCENTRANK.EXC PERCENTRANK.INC
array, quarter: QUARTILE QUARTILE.EXC QUARTILE.INC
array, share: TRIMMEAN
known_y, known_x: INTERCEPT RSQ SLOPE STEYX
x, known_y, known_x: FORECAST FORECAST.LINEAR
date, values, timeline, [season], [completion], [aggregation]: FORECAST.ETS
date, values, timeline, [confidence], [season], [completion], [aggregation]: FORECAST.ETS.CONFINT
values, timeline, [completion], [aggregation]: FORECAST.ETS.SEASONALITY
values, timeline, statistic, [season], [completion], [aggregation]: FORECAST.ETS.STAT
data, bins: FREQUENCY
known_y, [known_x], [new_x], [constant]: GROWTH TREND
known_y, [known_x], [constant], [statistics]: LINEST LOGEST
x_range, probabilities, low, [high]: PROB
year, month, day: DATE
start, end, unit: DATEDIF
text: DATEVALUE TIMEVALUE
date: DAY MONTH YEAR ISOWEEKNUM
time: HOUR MINUTE SECOND
start, months: EDATE EOMONTH
hour, minute, second: TIME
start, end, [holidays]: NETWORKDAYS
start, end, [weekend], [holidays]: NETWORKDAYS.INTL
end, start: DAYS
start, end, [european]: DAYS360
date, [type]: WEEKDAY WEEKNUM
start, days, [holidays]: WORKDAY
start, days, [weekend], [holidays]: WORKDAY.INTL
start, end, [basis]: YEARFRAC
issue, first_interest, settlement, rate, par, frequency, [basis], [method]: ACCRINT
issue, settlement, rate, par, [basis]: ACCRINTM
settlement, maturity, price, redemption, [basis]: DISC YIELDDISC
principal, rates: FVSCHEDULE
settlement, maturity, investment, redemption, [basis]: INTRATE
settlement, maturity, discount, redemption, [basis]: PRICEDISC
settlement, maturity, issue, rate, yield, [basis]: PRICEMAT
settlement, maturity, investment, discount, [basis]: RECEIVED
settlement, maturity, issue, rate, price, [basis]: YIELDMAT
rate, periods, value, first, last, type: CUMIPMT CUMPRINC
cost, salvage, life, period, [months]: DB
cost, salvage, life, period, [factor]: DDB
price, fraction: DOLLARDE DOLLARFR
nominal_rate, periods: EFFECT
effective_rate, periods: NOMINAL
rate, periods, payment, [present_value], [type]: FV
rate, period, periods, present_value, [future_value], [type]: IPMT PPMT
values, [guess]: IRR
rate, period, periods, present_value: ISPMT
values, finance_rate, reinvest_rate: MIRR
rate, payment, present_value, [future_value], [type]: NPER
rate, value1, [value2], …: NPV
rate, present_value, future_value: PDURATION
rate, periods, present_value, [future_value], [type]: PMT
rate, periods, payment, [future_value], [type]: PV
periods, payment, present_value, [future_value], [type], [guess]: RATE
periods, present_value, future_value: RRI
cost, salvage, life: SLN
cost, salvage, life, period: SYD
settlement, maturity, discount: TBILLEQ TBILLPRICE
settlement, maturity, price: TBILLYIELD
values, dates, [guess]: XIRR
rate, values, dates: XNPV
settlement, maturity, coupon, yield, frequency, [basis]: DURATION MDURATION
settlement, maturity, rate, yield, redemption, frequency, [basis]: PRICE
settlement, maturity, rate, price, redemption, frequency, [basis]: YIELD
settlement, maturity, issue, first_coupon, rate, yield, redemption, frequency, [basis]: ODDFPRICE
settlement, maturity, issue, first_coupon, rate, price, redemption, frequency, [basis]: ODDFYIELD
settlement, maturity, last_interest, rate, yield, redemption, frequency, [basis]: ODDLPRICE
settlement, maturity, last_interest, rate, price, redemption, frequency, [basis]: ODDLYIELD
settlement, maturity, frequency, [basis]: COUPDAYBS COUPDAYS COUPDAYSNC COUPNCD COUPNUM COUPPCD
cost, purchased, first_period, salvage, period, rate, [basis]: AMORDEGRC AMORLINC
cost, salvage, life, start, end, [factor], [no_switch]: VDB
x, n: BESSELI BESSELJ BESSELK BESSELY
lower, [upper]: ERF
number: BIN2DEC HEX2DEC OCT2DEC
number, [digits]: BIN2HEX BIN2OCT DEC2BIN DEC2HEX DEC2OCT HEX2BIN HEX2OCT OCT2BIN OCT2HEX
number1, number2: BITAND BITOR BITXOR
number, shift: BITLSHIFT BITRSHIFT
real, imaginary, [suffix]: COMPLEX
complex: IMABS IMAGINARY IMARGUMENT IMCONJUGATE IMCOS IMCOSH IMCOT IMCSC IMCSCH IMEXP IMLN IMLOG10 IMLOG2 IMREAL IMSEC IMSECH IMSIN IMSINH IMSQRT IMTAN
complex1, complex2: IMDIV IMSUB
complex, power: IMPOWER
complex1, [complex2], …: IMPRODUCT IMSUM
number, from_unit, to_unit: CONVERT
number1, [number2]: DELTA
number, [step]: GESTEP
function_number, range1, [range2], …: SUBTOTAL
database, field, criteria: DAVERAGE DCOUNT DCOUNTA DGET DMAX DMIN DPRODUCT DSTDEV DSTDEVP DSUM DVAR DVARP";

/// What the functions people use most do.
const PURPOSES: &str = "\
ABS The number without its sign
AND True if every condition is true
AVERAGE The average of the numbers
AVERAGEIF The average of the cells that meet a condition
AVERAGEIFS The average of the cells that meet several conditions
CEILING Rounds up to a multiple
CHOOSE Picks a value from a list by its position
CONCAT Joins texts
CONCATENATE Joins texts
COUNT Counts the cells with numbers
COUNTA Counts the cells that are not empty
COUNTBLANK Counts the empty cells
COUNTIF Counts the cells that meet a condition
COUNTIFS Counts the rows that meet several conditions
DATE A date from year, month and day
DATEDIF The years, months or days between two dates
DAY The day of a date
DAYS The days between two dates
EDATE The date some months before or after
EOMONTH The last day of a month
FILTER The rows that meet a condition
FIND The position of a text in another, upper and lower case matter
FLOOR Rounds down to a multiple
FV What an investment will be worth
HLOOKUP Looks for a value in the first row and returns one below it
HOUR The hour of a time
IF One value if a condition is true, another if it is false
IFERROR A value to show instead of an error
IFNA A value to show instead of #N/A
IFS The value of the first condition that is true
INDEX The value at a row and column of a range
INT Rounds down to a whole number
IRR The rate of return of a series of payments
ISBLANK True if the cell is empty
ISERROR True if the value is an error
ISNUMBER True if the value is a number
ISTEXT True if the value is text
LARGE The k-th largest number
LEFT The first characters of a text
LEN The number of characters
LET Names values to use them in a calculation
LOWER The text in lower case
MATCH The position of a value in a range
MAX The largest number
MAXIFS The largest number that meets the conditions
MEDIAN The number in the middle
MID Characters from the middle of a text
MIN The smallest number
MINIFS The smallest number that meets the conditions
MOD The rest of a division
MONTH The month of a date
NETWORKDAYS The working days between two dates
NOT True if the condition is false
NOW The date and time now
NPV The present value of a series of payments
OR True if any condition is true
PMT The payment of a loan
POWER A number raised to a power
PROPER The Text With Capitals
PV What an investment is worth now
RANDBETWEEN A random whole number between two numbers
RANK The rank of a number in a list
REPLACE Replaces characters by their position
RIGHT The last characters of a text
ROUND Rounds to a number of digits
ROUNDDOWN Rounds towards zero
ROUNDUP Rounds away from zero
SEARCH The position of a text in another
SEQUENCE A list of numbers that count up
SMALL The k-th smallest number
SORT Sorts a range
SQRT The square root
STDEV.S The standard deviation of a sample
SUBSTITUTE Replaces a text by another
SUBTOTAL A total that leaves out other subtotals
SUM Adds numbers
SUMIF Adds the cells that meet a condition
SUMIFS Adds the cells that meet several conditions
SUMPRODUCT Multiplies ranges cell by cell and adds the results
TEXT A number as text in a format
TEXTJOIN Joins texts with a separator
TIME A time from hours, minutes and seconds
TODAY The date today
TRANSPOSE Turns rows into columns
TRIM Removes extra spaces
UNIQUE The different values of a range
UPPER The text in upper case
VALUE The number a text stands for
VLOOKUP Looks for a value in the first column and returns one next to it
WEEKDAY The day of the week as a number
WEEKNUM The week of the year
WORKDAY The date some working days later
XLOOKUP Looks for a value in one range and returns the match from another
YEAR The year of a date";

/// A function: its name, its arguments and, for the common ones, what it does.
pub(super) struct Help {
    pub(super) name: &'static str,
    pub(super) arguments: &'static str,
    pub(super) purpose: &'static str,
}

/// All functions in alphabetical order.
pub(super) fn all() -> Vec<Help> {
    let purposes: HashMap<&str, &str> = PURPOSES
        .lines()
        .filter_map(|line| line.split_once(' '))
        .collect();
    let groups = ARGUMENTS.lines().filter_map(|line| line.rsplit_once(": "));
    // The first group takes nothing.
    let groups = groups.map(|(arguments, names)| (arguments.trim_start_matches(':'), names));
    let mut list: Vec<Help> = groups
        .flat_map(|(arguments, names)| names.split(' ').map(move |name| (name, arguments.trim())))
        .map(|(name, arguments)| Help {
            name,
            arguments,
            purpose: purposes.get(name).copied().unwrap_or_default(),
        })
        .collect();
    list.sort_by_key(|help| help.name);
    list
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashMap};

    use ironcalc_base::expressions::parser::{Node, new_parser_english};
    use ironcalc_base::expressions::types::CellReferenceRC;

    use super::*;

    #[test]
    fn the_list_is_that_of_the_calculator() {
        let list = all();
        let names: BTreeSet<&str> = list.iter().map(|h| h.name).collect();
        // As many as IronCalc 0.9.1 has, so none is missing if it knows them all.
        assert_eq!((list.len(), names.len()), (497, 497));
        let mut parser = new_parser_english(vec!["S".to_owned()], Vec::new(), HashMap::new());
        let context = CellReferenceRC {
            sheet: "S".to_owned(),
            row: 1,
            column: 1,
        };
        for name in &names {
            let node = parser.parse(&format!("{name}(1,2)"), &context);
            assert!(!matches!(node, Node::NamedFunctionKind { .. }), "{name}");
        }
        for line in PURPOSES.lines() {
            let name = line.split(' ').next().unwrap_or_default();
            assert!(names.contains(name), "{name}");
        }
    }
}
