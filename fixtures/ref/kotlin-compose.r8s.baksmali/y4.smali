.class public final Ly4;
.super Ljava/lang/Object;
.source "r8-map-id-cfa12b1cfa6a89a702474cfdabc2d0b684279175217082a2835bd280ff9faaa4"


# instance fields
.field public a:I

.field public b:I

.field public c:I

.field public final synthetic d:Lz4;


# direct methods
.method public constructor <init>(Lz4;)V
    .registers 2

    .line 1
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V

    .line 2
    .line 3
    .line 4
    iput-object p1, p0, Ly4;->d:Lz4;

    .line 5
    .line 6
    return-void
.end method


# virtual methods
.method public final a(I)I
    .registers 3

    .line 1
    iget-object v0, p0, Ly4;->d:Lz4;

    .line 2
    .line 3
    iget-object v0, v0, Lz4;->e:[I

    .line 4
    .line 5
    iget p0, p0, Ly4;->b:I

    .line 6
    .line 7
    add-int/2addr p0, p1

    .line 8
    aget p0, v0, p0

    .line 9
    .line 10
    return p0
.end method

.method public final b(I)Ljava/lang/Object;
    .registers 3

    .line 1
    iget-object v0, p0, Ly4;->d:Lz4;

    .line 2
    .line 3
    iget-object v0, v0, Lz4;->g:[Ljava/lang/Object;

    .line 4
    .line 5
    iget p0, p0, Ly4;->c:I

    .line 6
    .line 7
    add-int/2addr p0, p1

    .line 8
    aget-object p0, v0, p0

    .line 9
    .line 10
    return-object p0
.end method
