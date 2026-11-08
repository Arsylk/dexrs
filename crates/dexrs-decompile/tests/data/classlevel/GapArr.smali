# GapArr: Gap with ordinals <clinit> computes, so the order comes from the values array, whose
# first element is the instance of the constant R8 removed the field of (skipped).
.class public final enum Lt/GapArr;
.super Ljava/lang/Enum;
.source "SourceFile"

.field public static final enum b:Lt/GapArr;
.field public static final enum c:Lt/GapArr;
.field private static final synthetic d:[Lt/GapArr;

.method static constructor <clinit>()V
    .registers 8
    const/4 v7, 0x0
    new-instance v0, Lt/GapArr;
    const-string v1, "UNDEFINED"
    invoke-direct {v0, v1, v7}, Lt/GapArr;-><init>(Ljava/lang/String;I)V
    add-int/lit8 v7, v7, 0x1
    new-instance v1, Lt/GapArr;
    const-string v3, "SETUP"
    invoke-direct {v1, v3, v7}, Lt/GapArr;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lt/GapArr;->c:Lt/GapArr;
    add-int/lit8 v7, v7, 0x1
    new-instance v3, Lt/GapArr;
    const-string v5, "MOVING"
    invoke-direct {v3, v5, v7}, Lt/GapArr;-><init>(Ljava/lang/String;I)V
    sput-object v3, Lt/GapArr;->b:Lt/GapArr;
    filled-new-array {v0, v1, v3}, [Lt/GapArr;
    move-result-object v5
    sput-object v5, Lt/GapArr;->d:[Lt/GapArr;
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
