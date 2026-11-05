.class public Lfx/Outer;
.super Ljava/lang/Object;


# direct methods
.method static synthetic access$000(Lfx/Outer;)I
    .registers 2

    iget v0, p0, Lfx/Outer;->x:I

    return v0
.end method

.method public static use()I
    .registers 1

    const/4 v0, 0x0

    # getter for: Lfx/Outer;->x:I
    invoke-static {v0}, Lfx/Outer;->access$000(Lfx/Outer;)I

    move-result v0

    return v0
.end method
