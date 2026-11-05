.class public final Lfx/java/java17/Records$Point;
.super Lcom/android/tools/r8/RecordTag;
.source "Records.java"


# annotations
.annotation system Ldalvik/annotation/EnclosingClass;
    value = Lfx/java/java17/Records;
.end annotation

.annotation system Ldalvik/annotation/InnerClass;
    accessFlags = 0x19
    name = "Point"
.end annotation


# static fields
.field public static final ORIGIN:Lfx/java/java17/Records$Point;


# instance fields
.field private final x:I

.field private final y:I


# direct methods
.method private synthetic $record$equals(Ljava/lang/Object;)Z
    .registers 4

    instance-of v0, p1, Lfx/java/java17/Records$Point;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Records$Point;

    iget v0, p0, Lfx/java/java17/Records$Point;->x:I

    iget v1, p1, Lfx/java/java17/Records$Point;->x:I

    if-ne v0, v1, :cond_0

    iget v0, p0, Lfx/java/java17/Records$Point;->y:I

    iget p1, p1, Lfx/java/java17/Records$Point;->y:I

    if-ne v0, p1, :cond_0

    const/4 p1, 0x1

    return p1

    :cond_0
    const/4 p1, 0x0

    return p1
.end method

.method private synthetic $record$getFieldsAsObjects()[Ljava/lang/Object;
    .registers 3

    iget v0, p0, Lfx/java/java17/Records$Point;->x:I

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    iget v1, p0, Lfx/java/java17/Records$Point;->y:I

    invoke-static {v1}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v1

    filled-new-array {v0, v1}, [Ljava/lang/Object;

    move-result-object v0

    return-object v0
.end method

.method static constructor <clinit>()V
    .registers 2

    .line 18
    new-instance v0, Lfx/java/java17/Records$Point;

    const/4 v1, 0x0

    invoke-direct {v0, v1, v1}, Lfx/java/java17/Records$Point;-><init>(II)V

    sput-object v0, Lfx/java/java17/Records$Point;->ORIGIN:Lfx/java/java17/Records$Point;

    return-void
.end method

.method public constructor <init>(I)V
    .registers 2
    .param p1, "both"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "both"
        }
    .end annotation

    .line 22
    invoke-direct {p0, p1, p1}, Lfx/java/java17/Records$Point;-><init>(II)V

    .line 23
    return-void
.end method

.method public constructor <init>(II)V
    .registers 3
    .param p1, "x"    # I
    .param p2, "y"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "x",
            "y"
        }
    .end annotation

    .line 16
    invoke-direct {p0}, Lcom/android/tools/r8/RecordTag;-><init>()V

    iput p1, p0, Lfx/java/java17/Records$Point;->x:I

    iput p2, p0, Lfx/java/java17/Records$Point;->y:I

    return-void
.end method

.method public static of(II)Lfx/java/java17/Records$Point;
    .registers 3
    .param p0, "x"    # I
    .param p1, "y"    # I
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0,
            0x0
        }
        names = {
            "x",
            "y"
        }
    .end annotation

    .line 27
    new-instance v0, Lfx/java/java17/Records$Point;

    invoke-direct {v0, p0, p1}, Lfx/java/java17/Records$Point;-><init>(II)V

    return-object v0
.end method


# virtual methods
.method public final equals(Ljava/lang/Object;)Z
    .registers 3
    .param p1, "o"    # Ljava/lang/Object;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 16
    invoke-direct {p0, p1}, Lfx/java/java17/Records$Point;->$record$equals(Ljava/lang/Object;)Z

    move-result v0

    return v0
.end method

.method public final hashCode()I
    .registers 3

    .line 16
    iget v0, p0, Lfx/java/java17/Records$Point;->x:I

    iget v1, p0, Lfx/java/java17/Records$Point;->y:I

    invoke-static {v0, v1}, Lfx/java/java17/Records$1MinMax$0;->m(II)I

    move-result v0

    return v0
.end method

.method public manhattan()I
    .registers 3

    .line 32
    iget v0, p0, Lfx/java/java17/Records$Point;->x:I

    invoke-static {v0}, Ljava/lang/Math;->abs(I)I

    move-result v0

    iget v1, p0, Lfx/java/java17/Records$Point;->y:I

    invoke-static {v1}, Ljava/lang/Math;->abs(I)I

    move-result v1

    add-int/2addr v0, v1

    return v0
.end method

.method public plus(Lfx/java/java17/Records$Point;)Lfx/java/java17/Records$Point;
    .registers 6
    .param p1, "other"    # Lfx/java/java17/Records$Point;
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "other"
        }
    .end annotation

    .line 37
    new-instance v0, Lfx/java/java17/Records$Point;

    iget v1, p0, Lfx/java/java17/Records$Point;->x:I

    iget v2, p1, Lfx/java/java17/Records$Point;->x:I

    add-int/2addr v1, v2

    iget v2, p0, Lfx/java/java17/Records$Point;->y:I

    invoke-virtual {p1}, Lfx/java/java17/Records$Point;->y()I

    move-result v3

    add-int/2addr v2, v3

    invoke-direct {v0, v1, v2}, Lfx/java/java17/Records$Point;-><init>(II)V

    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 4

    .line 16
    invoke-direct {p0}, Lfx/java/java17/Records$Point;->$record$getFieldsAsObjects()[Ljava/lang/Object;

    move-result-object v0

    const-class v1, Lfx/java/java17/Records$Point;

    const-string v2, "x;y"

    invoke-static {v0, v1, v2}, Lfx/java/java17/Expr$Add$0;->m([Ljava/lang/Object;Ljava/lang/Class;Ljava/lang/String;)Ljava/lang/String;

    move-result-object v0

    return-object v0
.end method

.method public x()I
    .registers 2

    .line 16
    iget v0, p0, Lfx/java/java17/Records$Point;->x:I

    return v0
.end method

.method public y()I
    .registers 2

    .line 16
    iget v0, p0, Lfx/java/java17/Records$Point;->y:I

    return v0
.end method
