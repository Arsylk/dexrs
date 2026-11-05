.class public final Lfx/java/java17/Records$Point;
.super Lcom/android/tools/r8/RecordTag;
.source "SourceFile"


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

    return-void
.end method

.method public constructor <init>(II)V
    .registers 3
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
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    iput p1, p0, Lfx/java/java17/Records$Point;->x:I

    iput p2, p0, Lfx/java/java17/Records$Point;->y:I

    return-void
.end method

.method public static of(II)Lfx/java/java17/Records$Point;
    .registers 3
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
    .registers 4
    .annotation system Ldalvik/annotation/MethodParameters;
        accessFlags = {
            0x0
        }
        names = {
            "o"
        }
    .end annotation

    .line 16
    instance-of v0, p1, Lfx/java/java17/Records$Point;

    if-eqz v0, :cond_0

    check-cast p1, Lfx/java/java17/Records$Point;

    iget v0, p0, Lfx/java/java17/Records$Point;->x:I

    iget v1, p1, Lfx/java/java17/Records$Point;->x:I

    if-ne v0, v1, :cond_0

    iget p0, p0, Lfx/java/java17/Records$Point;->y:I

    iget p1, p1, Lfx/java/java17/Records$Point;->y:I

    if-ne p0, p1, :cond_0

    const/4 p0, 0x1

    return p0

    :cond_0
    const/4 p0, 0x0

    return p0
.end method

.method public final hashCode()I
    .registers 2

    .line 16
    iget v0, p0, Lfx/java/java17/Records$Point;->x:I

    iget p0, p0, Lfx/java/java17/Records$Point;->y:I

    mul-int/lit8 v0, v0, 0x1f

    add-int/2addr v0, p0

    return v0
.end method

.method public manhattan()I
    .registers 2

    .line 32
    iget v0, p0, Lfx/java/java17/Records$Point;->x:I

    invoke-static {v0}, Ljava/lang/Math;->abs(I)I

    move-result v0

    iget p0, p0, Lfx/java/java17/Records$Point;->y:I

    invoke-static {p0}, Ljava/lang/Math;->abs(I)I

    move-result p0

    add-int/2addr p0, v0

    return p0
.end method

.method public plus(Lfx/java/java17/Records$Point;)Lfx/java/java17/Records$Point;
    .registers 5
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

    iget p0, p0, Lfx/java/java17/Records$Point;->y:I

    invoke-virtual {p1}, Lfx/java/java17/Records$Point;->y()I

    move-result p1

    add-int/2addr p1, p0

    invoke-direct {v0, v1, p1}, Lfx/java/java17/Records$Point;-><init>(II)V

    return-object v0
.end method

.method public final toString()Ljava/lang/String;
    .registers 6

    .line 16
    iget v0, p0, Lfx/java/java17/Records$Point;->x:I

    invoke-static {v0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object v0

    iget p0, p0, Lfx/java/java17/Records$Point;->y:I

    invoke-static {p0}, Ljava/lang/Integer;->valueOf(I)Ljava/lang/Integer;

    move-result-object p0

    const/4 v1, 0x2

    new-array v1, v1, [Ljava/lang/Object;

    const/4 v2, 0x0

    aput-object v0, v1, v2

    const/4 v0, 0x1

    aput-object p0, v1, v0

    const-string p0, "x;y"

    invoke-virtual {p0}, Ljava/lang/String;->length()I

    move-result v3

    if-nez v3, :cond_0

    new-array p0, v2, [Ljava/lang/String;

    goto :goto_0

    :cond_0
    const-string v3, ";"

    invoke-virtual {p0, v3}, Ljava/lang/String;->split(Ljava/lang/String;)[Ljava/lang/String;

    move-result-object p0

    :goto_0
    new-instance v3, Ljava/lang/StringBuilder;

    const-class v4, Lfx/java/java17/Records$Point;

    invoke-virtual {v4}, Ljava/lang/Class;->getSimpleName()Ljava/lang/String;

    move-result-object v4

    invoke-direct {v3, v4}, Ljava/lang/StringBuilder;-><init>(Ljava/lang/String;)V

    const-string v4, "["

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    :goto_1
    array-length v4, p0

    if-ge v2, v4, :cond_2

    aget-object v4, p0, v2

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    const-string v4, "="

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    aget-object v4, v1, v2

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/Object;)Ljava/lang/StringBuilder;

    array-length v4, p0

    sub-int/2addr v4, v0

    if-eq v2, v4, :cond_1

    const-string v4, ", "

    invoke-virtual {v3, v4}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    :cond_1
    add-int/lit8 v2, v2, 0x1

    goto :goto_1

    :cond_2
    const-string p0, "]"

    invoke-virtual {v3, p0}, Ljava/lang/StringBuilder;->append(Ljava/lang/String;)Ljava/lang/StringBuilder;

    invoke-virtual {v3}, Ljava/lang/StringBuilder;->toString()Ljava/lang/String;

    move-result-object p0

    return-object p0
.end method

.method public x()I
    .registers 1

    .line 16
    iget p0, p0, Lfx/java/java17/Records$Point;->x:I

    return p0
.end method

.method public y()I
    .registers 1

    .line 16
    iget p0, p0, Lfx/java/java17/Records$Point;->y:I

    return p0
.end method
