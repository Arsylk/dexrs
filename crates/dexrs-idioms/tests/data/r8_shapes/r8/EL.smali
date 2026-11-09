.class final Lr8/EL;
.super Ljava/lang/Object;

# kotlin.enums.EnumEntriesList, R8-renamed (mobywatel wq.c): keeps the entries in a private final field.

.field private final b:[Ljava/lang/Enum;

.method public constructor <init>([Ljava/lang/Enum;)V
    .registers 2
    invoke-direct {p0}, Ljava/lang/Object;-><init>()V
    iput-object p1, p0, Lr8/EL;->b:[Ljava/lang/Enum;
    return-void
.end method

.method public final size()I
    .registers 2
    iget-object v0, p0, Lr8/EL;->b:[Ljava/lang/Enum;
    array-length v0, v0
    return v0
.end method
