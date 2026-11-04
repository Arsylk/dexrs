.class public Lfx/smali/v040/Names;
.super Ljava/lang/Object;
.source "Names.smali"


# static fields
.field public static ` `:I

.field public static `a b`:I

.field public static `a b`:J


# instance fields
.field public `a b`:Ljava/lang/String;

.field public `a b`:Z


# direct methods
.method public constructor <init>()V
    .registers 2

    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    const-string v0, "en quad"

    iput-object v0, p0, Lfx/smali/v040/Names;->`a b`:Ljava/lang/String;

    const/4 v0, 0x1

    iput-boolean v0, p0, Lfx/smali/v040/Names;->`a b`:Z

    return-void
.end method

.method public static `m n`(I)I
    .registers 2

    sget v0, Lfx/smali/v040/Names;->`a b`:I

    add-int/2addr v0, p0

    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I

    move-result v0

    return v0
.end method

.method public static `m n`(I)I
    .registers 2

    sget v0, Lfx/smali/v040/Names;->`a b`:I

    add-int/2addr v0, p0

    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I

    move-result v0

    return v0
.end method

.method public static `m n`(I)I
    .registers 2

    sget v0, Lfx/smali/v040/Names;->`a b`:I

    add-int/2addr v0, p0

    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I

    move-result v0

    return v0
.end method

.method public static `m n`(I)I
    .registers 2

    sget v0, Lfx/smali/v040/Names;->`a b`:I

    add-int/2addr v0, p0

    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I

    move-result v0

    return v0
.end method

.method public static `m n`(I)I
    .registers 2

    sget v0, Lfx/smali/v040/Names;->`a b`:I

    add-int/2addr v0, p0

    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I

    move-result v0

    return v0
.end method

.method public static `m n`(I)I
    .registers 2

    sget v0, Lfx/smali/v040/Names;->`a b`:I

    add-int/2addr v0, p0

    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I

    move-result v0

    return v0
.end method

.method public static `m n`(I)I
    .registers 2

    sget v0, Lfx/smali/v040/Names;->`a b`:I

    add-int/2addr v0, p0

    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I

    move-result v0

    return v0
.end method

.method public static `m n`(I)I
    .registers 2

    sget v0, Lfx/smali/v040/Names;->`a b`:I

    add-int/2addr v0, p0

    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I

    move-result v0

    return v0
.end method

.method public static `m n`(I)I
    .registers 2

    sget v0, Lfx/smali/v040/Names;->`a b`:I

    add-int/2addr v0, p0

    invoke-static {v0}, Lfx/smali/v040/Names;->`m n`(I)I

    move-result v0

    return v0
.end method

.method public static `m n`(I)I
    .registers 3

    sget-wide v0, Lfx/smali/v040/Names;->`a b`:J

    long-to-int v0, v0

    sput p0, Lfx/smali/v040/Names;->` `:I

    add-int/2addr v0, p0

    return v0
.end method


# virtual methods
.method public ` x `()Ljava/lang/String;
    .registers 3

    iget-object v0, p0, Lfx/smali/v040/Names;->`a b`:Ljava/lang/String;

    iget-boolean v1, p0, Lfx/smali/v040/Names;->`a b`:Z

    if-eqz v1, :cond_0

    const/4 v1, 0x2

    invoke-static {v1}, Lfx/smali/v040/Names;->`m n`(I)I

    :cond_0
    return-object v0
.end method
