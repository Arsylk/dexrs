# Put: the shape of mobywatel's k5.g$a. After building the constants, <clinit> fills a map
# from their locals (`m.put("packed", v2)`). The fallback's <clinit> keeps the puts, reading
# the constants' fields instead of the locals it drops.
.class public final enum Lt/Put;
.super Ljava/lang/Enum;
.source "SourceFile"

.field public static final enum a:Lt/Put;
.field public static final enum b:Lt/Put;
.field private static final synthetic c:[Lt/Put;
.field public static final m:Ljava/util/HashMap;

.method static constructor <clinit>()V
    .registers 6
    new-instance v0, Lt/Put;
    const-string v1, "SPREAD"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lt/Put;-><init>(Ljava/lang/String;I)V
    sput-object v0, Lt/Put;->a:Lt/Put;
    new-instance v1, Lt/Put;
    const-string v2, "PACKED"
    const/4 v3, 0x1
    invoke-direct {v1, v2, v3}, Lt/Put;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lt/Put;->b:Lt/Put;
    filled-new-array {v0, v1}, [Lt/Put;
    move-result-object v2
    sput-object v2, Lt/Put;->c:[Lt/Put;
    new-instance v2, Ljava/util/HashMap;
    invoke-direct {v2}, Ljava/util/HashMap;-><init>()V
    sput-object v2, Lt/Put;->m:Ljava/util/HashMap;
    const-string v3, "spread"
    invoke-virtual {v2, v3, v0}, Ljava/util/HashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    const-string v3, "packed"
    invoke-virtual {v2, v3, v1}, Ljava/util/HashMap;->put(Ljava/lang/Object;Ljava/lang/Object;)Ljava/lang/Object;
    return-void
.end method

.method private constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
