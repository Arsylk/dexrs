# Arr: ONE, TWO, THREE (DEX order ONE, THREE, TWO) built with ordinals <clinit> computes, so
# no ordinal can be read; the order comes from the array the synthetic $values() returns,
# which <clinit> stores into $VALUES.
.class public final enum Lt/Arr;
.super Ljava/lang/Enum;
.source "Arr.java"

.field public static final enum ONE:Lt/Arr;
.field public static final enum THREE:Lt/Arr;
.field public static final enum TWO:Lt/Arr;
.field private static final synthetic $VALUES:[Lt/Arr;

.method static constructor <clinit>()V
    .registers 6
    const/4 v5, 0x0
    new-instance v0, Lt/Arr;
    const-string v1, "ONE"
    invoke-direct {v0, v1, v5}, Lt/Arr;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lt/Arr;->ONE:Lt/Arr;
    add-int/lit8 v5, v5, 0x1
    new-instance v1, Lt/Arr;
    const-string v2, "TWO"
    invoke-direct {v1, v2, v5}, Lt/Arr;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lt/Arr;->TWO:Lt/Arr;
    add-int/lit8 v5, v5, 0x1
    new-instance v2, Lt/Arr;
    const-string v3, "THREE"
    invoke-direct {v2, v3, v5}, Lt/Arr;-><init>(Ljava/lang/String;I)V
    sput-object v2, Lt/Arr;->THREE:Lt/Arr;
    invoke-static {}, Lt/Arr;->$values()[Lt/Arr;
    move-result-object v3
    sput-object v3, Lt/Arr;->$VALUES:[Lt/Arr;
    return-void
.end method

.method private static synthetic $values()[Lt/Arr;
    .registers 3
    sget-object v0, Lt/Arr;->ONE:Lt/Arr;
    sget-object v1, Lt/Arr;->TWO:Lt/Arr;
    sget-object v2, Lt/Arr;->THREE:Lt/Arr;
    filled-new-array {v0, v1, v2}, [Lt/Arr;
    move-result-object v0
    return-object v0
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
