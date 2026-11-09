# En: an enum as R8 leaves it, its constants' fields renamed but not the names its
# <clinit> creates them with (DECOMPILE §2, Aliases): a, b and c are RED, GREEN and BLUE;
# d is built through a constructor that passes a name literal of its own (CONST); e's name
# is no identifier and f's is a keyword, so both keep their field names; the static field
# RED takes the name a constant claims and is renamed; g is the values array. EnUse reads
# the constants.
.class public final enum Lt/En;
.super Ljava/lang/Enum;
.source "SourceFile"

.field public static final enum a:Lt/En;
.field public static final enum b:Lt/En;
.field public static final enum c:Lt/En;
.field public static final enum d:Lt/En;
.field public static final enum e:Lt/En;
.field public static final enum f:Lt/En;
.field public static RED:I
.field private static final synthetic g:[Lt/En;

.method static constructor <clinit>()V
    .registers 4
    new-instance v0, Lt/En;
    const-string v1, "RED"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lt/En;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lt/En;->a:Lt/En;
    new-instance v0, Lt/En;
    const-string v1, "GREEN"
    const/4 v2, 0x1
    invoke-direct {v0, v1, v2}, Lt/En;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lt/En;->b:Lt/En;
    new-instance v0, Lt/En;
    const-string v1, "BLUE"
    const/4 v2, 0x2
    invoke-direct {v0, v1, v2}, Lt/En;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lt/En;->c:Lt/En;
    new-instance v0, Lt/En;
    invoke-direct {v0}, Lt/En;-><init>()V
    sput-object v0, Lt/En;->d:Lt/En;
    new-instance v0, Lt/En;
    const-string v1, "not-valid"
    const/4 v2, 0x4
    invoke-direct {v0, v1, v2}, Lt/En;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lt/En;->e:Lt/En;
    new-instance v0, Lt/En;
    const-string v1, "class"
    const/4 v2, 0x5
    invoke-direct {v0, v1, v2}, Lt/En;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lt/En;->f:Lt/En;
    const/4 v0, 0x6
    new-array v0, v0, [Lt/En;
    sput-object v0, Lt/En;->g:[Lt/En;
    return-void
.end method

.method private constructor <init>()V
    .registers 3
    const-string v0, "CONST"
    const/4 v1, 0x3
    invoke-direct {p0, v0, v1}, Lt/En;-><init>(Ljava/lang/String;I)V
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
