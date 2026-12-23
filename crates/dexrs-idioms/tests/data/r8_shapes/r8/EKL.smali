.class final Lr8/EKL;
.super Ljava/util/AbstractList;

# kotlin.enums.EnumEntriesList as kotlinc compiles it: its constructor checks the parameter too.

.field private final entries:[Ljava/lang/Enum;

.method public constructor <init>([Ljava/lang/Enum;)V
    .registers 3
    const-string v0, "entries"
    invoke-static {p1, v0}, Lkotlin/jvm/internal/Intrinsics;->checkNotNullParameter(Ljava/lang/Object;Ljava/lang/String;)V
    invoke-direct {p0}, Ljava/util/AbstractList;-><init>()V
    iput-object p1, p0, Lr8/EKL;->entries:[Ljava/lang/Enum;
    return-void
.end method

.method public final size()I
    .registers 2
    iget-object v0, p0, Lr8/EKL;->entries:[Ljava/lang/Enum;
    array-length v0, v0
    return v0
.end method

.method public final get(I)Ljava/lang/Object;
    .registers 3
    iget-object v0, p0, Lr8/EKL;->entries:[Ljava/lang/Enum;
    aget-object v0, v0, p1
    return-object v0
.end method
