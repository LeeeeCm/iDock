using System.Globalization;

namespace IDock;

internal readonly record struct ChineseDate(string Lunar, string Short, string Events, string Shift)
{
    internal string Summary => string.Join(" · ",new[]{Lunar,Events,Shift switch
        { "休"=>"放假", "班"=>"调休上班", _=>"" }}.Where(s=>s.Length>0));
}

internal static class ChineseDates
{
    private static readonly ChineseLunisolarCalendar Calendar=new();
    private static readonly string[] Months="正月 二月 三月 四月 五月 六月 七月 八月 九月 十月 冬月 腊月".Split();
    private static readonly string[] Terms="小寒 大寒 立春 雨水 惊蛰 春分 清明 谷雨 立夏 小满 芒种 夏至 小暑 大暑 立秋 处暑 白露 秋分 寒露 霜降 立冬 小雪 大雪 冬至".Split();

    // Hong Kong Observatory, UTC+8. Two day numbers per month, starting in January.
    // https://www.hko.gov.hk/tc/gts/time/calendar/text/files/T2026c.txt
    private static readonly string[] TermDays=[
        "062004190520041905200521062207220722082307220721", // 2020
        "052003180520042005210521072207230723082307220721",
        "052004190520052005210621072307230723082307220722",
        "052004190621052006210621072308230823082408220722",
        "062004190520041905200521062207220722082307220621",
        "052003180520042005210521072207230723082307220721",
        "052004180520052005210521072307230723082307220722",
        "052004190621052006210621072308230823082307220722",
        "062004190520041905200521062207220722082307220621",
        "052003180520042005210521072207230723082307220721",
        "052004180520052005210521072307230723082307220722",
        "052004190621052006210621072308230823082307220722",
        "062004190520041905200521062207220722082307220621",
        "052003180520042005210521072207230723082307220721",
        "052004180520052005210521072307230723082307220722",
        "052004190621052005210621072307230823082307220722"
    ];

    // State Council annual arrangements, including weekend workdays.
    // https://www.gov.cn/zhengce/zhengceku/202511/content_7047091.htm
    // https://www.gov.cn/zhengce/content/202611/content_7085101.htm
    private static string Shift(int year,int md) => (year,md) switch
    {
        (2026,104 or 214 or 228 or 509 or 920 or 1010) or (2027,131 or 214 or 508 or 926 or 1009) => "班",
        (2026 or 2027,>=101 and <=103 or >=501 and <=505 or >=1001 and <=1007) => "休",
        (2026,>=215 and <=223 or >=404 and <=406 or >=619 and <=621 or >=925 and <=927) => "休",
        (2027,>=205 and <=213 or >=403 and <=405 or 609 or 915) => "休",
        _=>""
    };

    internal static ChineseDate For(DateTime date)
    {
        int md=date.Month*100+date.Day;
        var events=new List<string>();
        string lunar="", brief="";
        if (date>=Calendar.MinSupportedDateTime && date<=Calendar.MaxSupportedDateTime)
        {
            int year=Calendar.GetYear(date), raw=Calendar.GetMonth(date), day=Calendar.GetDayOfMonth(date);
            int leap=Calendar.GetLeapMonth(year);
            int month=leap>0 && raw>=leap ? raw-1 : raw;
            string monthName=(raw==leap ? "闰" : "")+Months[month-1];
            string dayName=day switch
            {
                10=>"初十",20=>"二十",30=>"三十",
                _=> (day<10 ? "初" : day<20 ? "十" : "廿")+"十一二三四五六七八九"[day%10]
            };
            int cycle=Calendar.GetSexagenaryYear(date)-1;
            lunar=$"农历 {"甲乙丙丁戊己庚辛壬癸"[cycle%10]}{"子丑寅卯辰巳午未申酉戌亥"[cycle%12]}{"鼠牛虎兔龙蛇马羊猴鸡狗猪"[cycle%12]}年 {monthName}{dayName}";
            brief=day==1 ? monthName : dayName;
            if (raw==Calendar.GetMonthsInYear(year) && day==Calendar.GetDaysInMonth(year,raw))
                events.Add("除夕");
            else if (raw!=leap && ((month*100+day) switch
            {
                101=>"春节",115=>"元宵节",202=>"龙抬头",505=>"端午节",707=>"七夕",
                715=>"中元节",815=>"中秋节",909=>"重阳节",1208=>"腊八节",_=>null
            }) is string festival) events.Add(festival);
        }
        if (date.Year>=2020 && date.Year<2020+TermDays.Length)
        {
            int index=(date.Month-1)*2+(date.Day>15 ? 1 : 0);
            if (date.Day==int.Parse(TermDays[date.Year-2020].AsSpan(index*2,2),CultureInfo.InvariantCulture))
                events.Add(index==6 ? "清明节" : Terms[index]);
        }
        if ((md switch
        {
            101=>"元旦",214=>"情人节",308=>"妇女节",312=>"植树节",501=>"劳动节",504=>"青年节",
            601=>"儿童节",701=>"建党节",801=>"建军节",910=>"教师节",1001=>"国庆节",
            1224=>"平安夜",1225=>"圣诞节",_=>null
        }) is string solar) events.Add(solar);
        if (date.DayOfWeek==DayOfWeek.Sunday)
        {
            if (md is >=508 and <=514) events.Add("母亲节");
            if (md is >=615 and <=621) events.Add("父亲节");
        }
        return new(lunar,events.FirstOrDefault() ?? brief,string.Join(" · ",events),Shift(date.Year,md));
    }
}
