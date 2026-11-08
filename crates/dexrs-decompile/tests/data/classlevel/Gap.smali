# Gap: R8 removed the field of the unused constant UNDEFINED (ordinal 0) and kept its
# instance in the values array; the fields c (SETUP, ordinal 1) and b (MOVING, ordinal 2)
# carry R8's names, so their DEX order is b, c.
.class public final enum Lt/Gap;
.super Ljava/lang/Enum;
.source "SourceFile"

.field public static final enum b:Lt/Gap;
.field public static final enum c:Lt/Gap;
.field private static final synthetic d:[Lt/Gap;

.method static constructor <clinit>()V
    .registers 8
    new-instance v0, Lt/Gap;
    const-string v1, "UNDEFINED"
    const/4 v2, 0x0
    invoke-direct {v0, v1, v2}, Lt/Gap;-><init>(Ljava/lang/String;I)V
    new-instance v1, Lt/Gap;
    const-string v3, "SETUP"
    const/4 v4, 0x1
    invoke-direct {v1, v3, v4}, Lt/Gap;-><init>(Ljava/lang/String;I)V
    sput-object v1, Lt/Gap;->c:Lt/Gap;
    new-instance v3, Lt/Gap;
    const-string v5, "MOVING"
    const/4 v6, 0x2
    invoke-direct {v3, v5, v6}, Lt/Gap;-><init>(Ljava/lang/String;I)V
    sput-object v3, Lt/Gap;->b:Lt/Gap;
    const/4 v5, 0x3
    new-array v5, v5, [Lt/Gap;
    aput-object v0, v5, v2
    aput-object v1, v5, v4
    aput-object v3, v5, v6
    sput-object v5, Lt/Gap;->d:[Lt/Gap;
    return-void
.end method

.method public constructor <init>(Ljava/lang/String;I)V
    .registers 3
    invoke-direct {p0, p1, p2}, Ljava/lang/Enum;-><init>(Ljava/lang/String;I)V
    return-void
.end method
