.class public final Lfx/java/java17/Patterns$Money;
.super Ljava/lang/Object;
.source "Patterns.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Patterns;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Money"
.end annotation


# instance fields
.field private final cents:J


# direct methods
.method public constructor <init>(J)V
    .registers 3
    .param p1, "cents"    # J
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "cents"
        }
    .end annotation

    .line 31
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 32
    iput-wide p1, p0, Lfx/java/java17/Patterns$Money;->cents:J

    .line 33
    return-void
.end method


# virtual methods
.method public equals(Ljava/lang/Object;)Z
    .registers 7
    .param p1, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 37
    instance-of v0, p1, Lfx/java/java17/Patterns$Money;

    if-eqz v0, :cond_0

    move-object v0, p1

    check-cast v0, Lfx/java/java17/Patterns$Money;

    .local v0, "m":Lfx/java/java17/Patterns$Money;
    iget-wide v1, v0, Lfx/java/java17/Patterns$Money;->cents:J

    iget-wide v3, p0, Lfx/java/java17/Patterns$Money;->cents:J

    cmp-long v1, v1, v3

    if-nez v1, :cond_0

    const/4 v1, 0x1

    goto :goto_0

    .end local v0    # "m":Lfx/java/java17/Patterns$Money;
    :cond_0
    const/4 v1, 0x0

    :goto_0
    return v1
.end method

.method public hashCode()I
    .registers 3

    .line 42
    iget-wide v0, p0, Lfx/java/java17/Patterns$Money;->cents:J

    invoke-static {v0, v1}, Ljava/lang/Long;->hashCode(J)I

    move-result v0

    return v0
.end method
