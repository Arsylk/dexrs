.class public final Lpb/Wire;
.super Ljava/lang/Object;
.source "Wire.java"


# static fields
.field static K:[J


# instance fields
.field payload_:Ljava/lang/Object;


# direct methods
.method static constructor <clinit>()V
    .registers 4

    .line 13
    const/4 v0, 0x2

    new-array v0, v0, [J

    sput-object v0, Lpb/Wire;->K:[J

    .line 16
    sget-object v0, Lpb/Wire;->K:[J

    const/4 v1, 0x0

    const-wide/32 v2, 0x3cdaf2a8

    aput-wide v2, v0, v1

    .line 17
    sget-object v0, Lpb/Wire;->K:[J

    const/4 v1, 0x1

    const-wide/32 v2, 0x7368db38

    aput-wide v2, v0, v1

    .line 18
    return-void
.end method

.method public constructor <init>()V
    .registers 1

    .line 12
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    return-void
.end method

.method public static set(Lpb/Wire;Ljava/lang/reflect/Field;Ljava/lang/Object;)V
    .registers 6
    .param p0, "target"    # Lpb/Wire;
    .param p1, "field"    # Ljava/lang/reflect/Field;
    .param p2, "value"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0,
            0x0
        }
        names = {
            "target",
            "field",
            "value"
        }
    .end annotation

    .line 23
    if-eqz p0, :cond_0

    invoke-virtual {p1}, Ljava/lang/reflect/Field;->getDeclaringClass()Ljava/lang/Class;

    move-result-object v0

    const-class v1, Lpb/Wire;

    if-ne v0, v1, :cond_0

    invoke-virtual {p1}, Ljava/lang/reflect/Field;->getType()Ljava/lang/Class;

    move-result-object v0

    const-class v1, Ljava/lang/Object;

    if-ne v0, v1, :cond_0

    .line 26
    sget-object v0, Lpb/UnsafeUtil;->UNSAFE:Lsun/misc/Unsafe;

    invoke-static {p1}, Lpb/UnsafeUtil;->objectFieldOffset(Ljava/lang/reflect/Field;)J

    move-result-wide v1

    invoke-virtual {v0, p0, v1, v2, p2}, Lsun/misc/Unsafe;->putObject(Ljava/lang/Object;JLjava/lang/Object;)V

    .line 27
    return-void

    .line 24
    :cond_0
    new-instance v0, Ljava/lang/IllegalArgumentException;

    const-string v1, "not an Object field of a Wire"

    invoke-direct {v0, v1}, Ljava/lang/IllegalArgumentException;-><init>(Ljava/lang/String;)V

    throw v0
.end method
