# Dot: like t/Det, but its constant bodies t/DotA and t/DotB carry EnclosingClass annotations
# naming the unrelated class t/DotHost, which puts them in DotHost's unit (rule (1) of the
# units comes first): the bodies are outside the enum's unit. <clinit> creates them; Java
# cannot create an enum class, so the fallback's <clinit> drops that creation too.
.class public abstract enum Lt/Dot;
.super Ljava/lang/Enum;
.source "SourceFile"

.field public static final enum a:Lt/Dot;
.field public static final enum b:Lt/Dot;
.field private static final synthetic c:[Lt/Dot;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Lt/DotA;
    invoke-direct {v0}, Lt/DotA;-><init>()V
    sput-object v0, Lt/Dot;->a:Lt/Dot;
    new-instance v1, Lt/DotB;
    invoke-direct {v1}, Lt/DotB;-><init>()V
    sput-object v1, Lt/Dot;->b:Lt/Dot;
    filled-new-array {v0, v1}, [Lt/Dot;
    move-result-object v2
    sput-object v2, Lt/Dot;->c:[Lt/Dot;
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method public abstract k()I
.end method
